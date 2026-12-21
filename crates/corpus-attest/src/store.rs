//! Anti-replay staging store.
//!
//! The contract uses a SQLite table with `PRIMARY KEY (cook_session_id,
//! kind_code)` and a `UNIQUE` payload hash. `rusqlite` is not declared in the
//! workspace, so this store keeps the same semantics in a versioned JSONL file
//! (one record per line, atomic rewrite): the unique key is enforced on every
//! `stage`, and a second attempt returns [`AttestError::AlreadyAttested`].

use std::path::{Path, PathBuf};

use chrono::{SecondsFormat, Utc};
use corpus_extract::canonical::canonical_json;
use corpus_extract::kinds::ReceiptKind;
use corpus_extract::types::StageInput;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::payload::{build_safety_eval, build_verified_cook, canonicalize_and_hash};

/// Typed errors of the attestation layer.
#[derive(Debug, thiserror::Error)]
pub enum AttestError {
    /// Payload violates its schema.
    #[error("E_INVALID_PAYLOAD: {0}")]
    InvalidPayload(String),
    /// Mandatory field absent.
    #[error("E_MISSING_FIELD: {0}")]
    MissingField(&'static str),
    /// Anti-replay: the session/kind pair was already staged.
    #[error("E_ALREADY_ATTESTED: cook_session_id already staged for this kind")]
    AlreadyAttested,
    /// Kind unknown or not attestable.
    #[error("E_KIND_UNKNOWN: {0}")]
    UnknownKind(u32),
    /// JSON failure.
    #[error("E_JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// I/O failure.
    #[error("E_IO: {0}")]
    Io(#[from] std::io::Error),
    /// Ed25519 signature verification failed.
    #[error("E_BAD_SIGNATURE")]
    BadSignature,
    /// Store inconsistency.
    #[error("E_STORE: {0}")]
    Store(String),
}

impl AttestError {
    /// Stable machine code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidPayload(_) => "E_INVALID_PAYLOAD",
            Self::MissingField(_) => "E_MISSING_FIELD",
            Self::AlreadyAttested => "E_ALREADY_ATTESTED",
            Self::UnknownKind(_) => "E_KIND_UNKNOWN",
            Self::Json(_) => "E_JSON",
            Self::Io(_) => "E_IO",
            Self::BadSignature => "E_BAD_SIGNATURE",
            Self::Store(_) => "E_STORE",
        }
    }
}

impl From<corpus_extract::CorpusError> for AttestError {
    fn from(error: corpus_extract::CorpusError) -> Self {
        match error {
            corpus_extract::CorpusError::Json(error) => Self::Json(error),
            corpus_extract::CorpusError::Io(error) => Self::Io(error),
            other => Self::InvalidPayload(other.to_string()),
        }
    }
}

/// One persisted staging record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StagedRecord {
    /// Anti-replay key (first part).
    pub cook_session_id: String,
    /// Anti-replay key (second part).
    pub kind_code: u16,
    /// SHA-256 of the canonical payload (the NexusZT `receiptId`).
    pub payload_sha256: String,
    /// Canonical request body `{"kind_code":N,"payload":{...}}`.
    pub body_json: String,
    /// `staged` | `posted` | `duplicate` | `failed`.
    pub status: String,
    /// Attempts so far.
    pub attempts: i64,
    /// Last error, if any.
    pub last_error: Option<String>,
    /// Receipt id returned by NexusZT.
    pub receipt_id: Option<String>,
    /// Raw seal response.
    pub response_json: Option<String>,
    /// Creation timestamp.
    pub created_at: String,
    /// Post timestamp.
    pub posted_at: Option<String>,
}

/// Result of staging one input.
#[derive(Debug, Clone)]
pub struct StagedAttestation {
    /// Cook session id.
    pub cook_session_id: String,
    /// Kind code.
    pub kind_code: u16,
    /// Canonical payload.
    pub payload_json: String,
    /// Payload hash.
    pub payload_sha256: String,
    /// Canonical request body.
    pub body_json: String,
    /// Staging timestamp.
    pub staged_at: String,
}

/// Aggregate store counters.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct StoreStats {
    /// All records.
    pub total: usize,
    /// Pending records.
    pub staged: usize,
    /// Successfully sealed.
    pub posted: usize,
    /// Remote duplicates.
    pub duplicate: usize,
    /// Failed records.
    pub failed: usize,
}

/// JSONL-backed staging store with the contract's unique-key semantics.
pub struct AttestationStore {
    path: PathBuf,
    records: Vec<StagedRecord>,
}

impl AttestationStore {
    /// Opens (or creates) the store at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`AttestError::Io`] or [`AttestError::Json`] when the file
    /// cannot be read or parsed.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, AttestError> {
        let path = path.into();
        let records = if path.exists() {
            let raw = std::fs::read_to_string(&path)?;
            let mut records = Vec::new();
            for line in raw.lines().filter(|line| !line.trim().is_empty()) {
                records.push(serde_json::from_str::<StagedRecord>(line)?);
            }
            records
        } else {
            Vec::new()
        };
        Ok(Self { path, records })
    }

    /// Path of the backing file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stages one merged input, enforcing anti-replay.
    ///
    /// # Errors
    ///
    /// Returns [`AttestError::UnknownKind`] for a non-attestable kind,
    /// [`AttestError::AlreadyAttested`] when `(cook_session_id, kind_code)` or
    /// the payload hash already exists, and validation errors otherwise.
    pub fn stage(
        &mut self,
        kind: ReceiptKind,
        input: &StageInput,
    ) -> Result<StagedAttestation, AttestError> {
        if !corpus_extract::kinds::is_attestable(kind) {
            return Err(AttestError::UnknownKind(kind.code()));
        }
        if input.cook_session_id.trim().is_empty() || input.cook_session_id.len() > 128 {
            return Err(AttestError::InvalidPayload(
                "cook_session_id vacío o demasiado largo".into(),
            ));
        }
        let kind_code =
            u16::try_from(kind.code()).map_err(|_| AttestError::UnknownKind(kind.code()))?;

        let (payload_json, payload_sha256) = match kind {
            ReceiptKind::SafetyEvaluation => {
                let payload = build_safety_eval(input)?;
                canonicalize_and_hash(&payload)?
            }
            ReceiptKind::VerifiedCook => {
                let payload = build_verified_cook(input)?;
                canonicalize_and_hash(&payload)?
            }
            _ => {
                return Err(AttestError::InvalidPayload(
                    "los kinds privados 100-106 requieren esquema dedicado; no se fabrican desde el orquestador".into(),
                ));
            }
        };

        if self.records.iter().any(|record| {
            record.cook_session_id == input.cook_session_id && record.kind_code == kind_code
        }) {
            return Err(AttestError::AlreadyAttested);
        }
        if self
            .records
            .iter()
            .any(|record| record.payload_sha256 == payload_sha256)
        {
            return Err(AttestError::AlreadyAttested);
        }

        let payload_value: serde_json::Value = serde_json::from_str(&payload_json)?;
        let body_json =
            canonical_json(&json!({"kind_code": kind.code(), "payload": payload_value}))?;
        let now = now_rfc3339();
        self.records.push(StagedRecord {
            cook_session_id: input.cook_session_id.clone(),
            kind_code,
            payload_sha256: payload_sha256.clone(),
            body_json: body_json.clone(),
            status: "staged".to_string(),
            attempts: 0,
            last_error: None,
            receipt_id: None,
            response_json: None,
            created_at: now.clone(),
            posted_at: None,
        });
        self.save()?;
        Ok(StagedAttestation {
            cook_session_id: input.cook_session_id.clone(),
            kind_code,
            payload_json,
            payload_sha256,
            body_json,
            staged_at: now,
        })
    }

    /// Marks a record as sealed.
    ///
    /// # Errors
    ///
    /// Returns [`AttestError::Store`] when the record does not exist.
    pub fn mark_posted(
        &mut self,
        cook_session_id: &str,
        kind_code: u16,
        receipt_id: &str,
        response_json: &str,
    ) -> Result<(), AttestError> {
        self.update(cook_session_id, kind_code, |record| {
            record.status = "posted".to_string();
            record.receipt_id = Some(receipt_id.to_string());
            record.response_json = Some(response_json.to_string());
            record.posted_at = Some(now_rfc3339());
            record.attempts += 1;
            record.last_error = None;
        })
    }

    /// Marks a record as a remote duplicate.
    ///
    /// # Errors
    ///
    /// Returns [`AttestError::Store`] when the record does not exist.
    pub fn mark_duplicate(
        &mut self,
        cook_session_id: &str,
        kind_code: u16,
        detail: &str,
    ) -> Result<(), AttestError> {
        self.update(cook_session_id, kind_code, |record| {
            record.status = "duplicate".to_string();
            record.attempts += 1;
            record.last_error = Some(detail.to_string());
        })
    }

    /// Marks a record as failed (never `posted`).
    ///
    /// # Errors
    ///
    /// Returns [`AttestError::Store`] when the record does not exist.
    pub fn mark_failed(
        &mut self,
        cook_session_id: &str,
        kind_code: u16,
        detail: &str,
    ) -> Result<(), AttestError> {
        self.update(cook_session_id, kind_code, |record| {
            record.status = "failed".to_string();
            record.attempts += 1;
            record.last_error = Some(detail.to_string());
        })
    }

    /// Applies a mutation to one record and persists.
    fn update(
        &mut self,
        cook_session_id: &str,
        kind_code: u16,
        mutate: impl FnOnce(&mut StagedRecord),
    ) -> Result<(), AttestError> {
        let record = self
            .records
            .iter_mut()
            .find(|record| {
                record.cook_session_id == cook_session_id && record.kind_code == kind_code
            })
            .ok_or_else(|| {
                AttestError::Store(format!(
                    "registro {cook_session_id}/{kind_code} inexistente"
                ))
            })?;
        mutate(record);
        self.save()
    }

    /// Records pending or failed.
    #[must_use]
    pub fn pending(&self) -> Vec<&StagedRecord> {
        self.records
            .iter()
            .filter(|record| matches!(record.status.as_str(), "staged" | "failed"))
            .collect()
    }

    /// Aggregate counters.
    #[must_use]
    pub fn stats(&self) -> StoreStats {
        let mut stats = StoreStats::default();
        for record in &self.records {
            stats.total += 1;
            match record.status.as_str() {
                "staged" => stats.staged += 1,
                "posted" => stats.posted += 1,
                "duplicate" => stats.duplicate += 1,
                "failed" => stats.failed += 1,
                _ => {}
            }
        }
        stats
    }

    /// All records (read-only).
    #[must_use]
    pub fn records(&self) -> &[StagedRecord] {
        &self.records
    }

    /// Persists the store atomically (temporary file + rename).
    ///
    /// # Errors
    ///
    /// Returns [`AttestError::Io`] or [`AttestError::Json`].
    pub fn save(&self) -> Result<(), AttestError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let mut out = String::new();
        for record in &self.records {
            out.push_str(&serde_json::to_string(record)?);
            out.push('\n');
        }
        let mut temporary = self.path.as_os_str().to_os_string();
        temporary.push(".tmp");
        let temporary = PathBuf::from(temporary);
        std::fs::write(&temporary, out)?;
        std::fs::rename(&temporary, &self.path)?;
        Ok(())
    }
}

/// Current UTC timestamp, seconds precision.
#[must_use]
pub fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[cfg(test)]
mod tests {
    use corpus_extract::kinds::ReceiptKind;
    use corpus_extract::types::{SafetyVerdict, StageInput};

    use super::{AttestError, AttestationStore};

    fn input() -> StageInput {
        StageInput {
            recipe_ref_sha256: "a".repeat(64),
            cook_session_id: "0190f3a0-7c1e-7c3a-9d0e-1a2b3c4d5e6f".into(),
            household_id: Some("0190f3a0-8d2e-7c3a-9d0e-1a2b3c4d5e6f".into()),
            temp_interna_min_c: Some(74),
            ccp_results_bitfield: 3,
            allergen_flags_bitfield: 4,
            vulnerable_group_flags_bitfield: 0,
            verdict: SafetyVerdict::Caution,
            evaluated_at_epoch_s: Some(1_798_000_000),
            completed_at_epoch_s: Some(1_798_003_600),
            safety_eval_refs_sha256: vec!["b".repeat(64)],
            feedback_rating_centistars: Some(450),
            membership_fresh: true,
            constraints_fresh_hash: "c".repeat(64),
            fact_source: "sazn-server-db-export".into(),
        }
    }

    #[test]
    fn second_stage_is_already_attested() {
        let dir = std::env::temp_dir().join("sazn-attest-store-test");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("attestations.jsonl");
        std::fs::remove_file(&path).ok();
        let mut store = AttestationStore::open(&path).unwrap_or_else(|_| unreachable!());
        assert!(store.stage(ReceiptKind::SafetyEvaluation, &input()).is_ok());
        assert!(matches!(
            store.stage(ReceiptKind::SafetyEvaluation, &input()),
            Err(AttestError::AlreadyAttested)
        ));
        assert_eq!(store.stats().staged, 1);
        let reopened = AttestationStore::open(&path).unwrap_or_else(|_| unreachable!());
        assert_eq!(reopened.stats().total, 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn body_is_canonical() {
        let dir = std::env::temp_dir().join("sazn-attest-store-test-2");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("attestations.jsonl");
        std::fs::remove_file(&path).ok();
        let mut store = AttestationStore::open(&path).unwrap_or_else(|_| unreachable!());
        let staged = store
            .stage(ReceiptKind::SafetyEvaluation, &input())
            .unwrap_or_else(|_| unreachable!());
        assert!(staged
            .body_json
            .starts_with(r#"{"kind_code":1,"payload":{"#));
        assert!(!staged.body_json.contains('.'));
        std::fs::remove_dir_all(&dir).ok();
    }
}
