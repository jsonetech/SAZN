//! Attestation run: merge seeds with session facts, stage, optionally seal.

use corpus_extract::kinds::ReceiptKind;
use corpus_extract::stage::merge;
use corpus_extract::types::{SessionFacts, StageSeed};
use serde::Serialize;
use std::collections::BTreeMap;

use crate::sealer::{post_receipt, SealError};
use crate::store::{AttestError, AttestationStore};

/// Live sealing configuration.
#[derive(Debug, Clone)]
pub struct PostConfig {
    /// Gateway base URL.
    pub base_url: String,
    /// Bearer token.
    pub token: String,
    /// Optional Ed25519 public key (hex) to verify the receipt signature.
    pub pubkey_hex: Option<String>,
    /// Signature preimage: `payload_sha256` or `body_sha256`.
    pub sig_preimage: String,
}

/// Outcome of one attestation run.
#[derive(Debug, Clone, Default, Serialize)]
pub struct AttestReport {
    /// Seeds read.
    pub seeds_total: usize,
    /// Seeds with a matching session.
    pub matched_sessions: usize,
    /// Newly staged.
    pub staged: usize,
    /// Rejected by local anti-replay.
    pub already_attested: usize,
    /// Sealed successfully.
    pub posted: usize,
    /// Remote duplicates.
    pub duplicates_remote: usize,
    /// Rejected with 400.
    pub rejected_400: usize,
    /// Fail-closed sealing failures (503/429/502/504).
    pub failed_not_sealed: usize,
    /// Other failures.
    pub failed_other: usize,
    /// Verified signatures.
    pub signatures_verified: usize,
    /// `receiptId` different from `payload_sha256`.
    pub receipt_id_mismatch: usize,
    /// Pending rows after the run.
    pub pending_after: usize,
    /// Whether this was a dry run.
    pub dry_run: bool,
    /// Whether the run finished in an acceptable state.
    pub ok: bool,
}

/// Runs the attestation over seeds and sessions.
///
/// # Errors
///
/// Returns [`AttestError`] when staging cannot be persisted or, with
/// `fail_fast`, at the first sealing failure.
#[allow(clippy::too_many_lines)] // One linear run over the contract's sealing states.
pub async fn execute(
    seeds: &[StageSeed],
    sessions: &[SessionFacts],
    store: &mut AttestationStore,
    kind: ReceiptKind,
    post: Option<&PostConfig>,
    fail_fast: bool,
) -> Result<AttestReport, AttestError> {
    let by_ref: BTreeMap<&str, &SessionFacts> = sessions
        .iter()
        .map(|facts| (facts.recipe_ref_sha256.as_str(), facts))
        .collect();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|error| AttestError::Store(error.to_string()))?;

    let mut report = AttestReport {
        seeds_total: seeds.len(),
        dry_run: post.is_none(),
        ..AttestReport::default()
    };

    for seed in seeds {
        let Some(facts) = by_ref.get(seed.recipe_ref_sha256.as_str()) else {
            continue;
        };
        report.matched_sessions += 1;
        let input = match merge(kind, seed, facts) {
            Ok(input) => input,
            Err(error) => {
                tracing::warn!(error = %error, "merge inválido");
                report.failed_other += 1;
                continue;
            }
        };
        let staged = match store.stage(kind, &input) {
            Ok(staged) => {
                report.staged += 1;
                staged
            }
            Err(AttestError::AlreadyAttested) => {
                report.already_attested += 1;
                continue;
            }
            Err(error) => {
                tracing::warn!(error = %error, "stage falló");
                report.failed_other += 1;
                continue;
            }
        };

        let Some(config) = post else {
            continue;
        };
        match post_receipt(&client, &config.base_url, &config.token, &staged.body_json).await {
            Ok(response) => {
                // NexusZT returns receiptId = sha256(canonical full ACP receipt),
                // not the caller payload hash (verified against
                // nexus-gateway receipts.rs). The repo wins: the difference is
                // recorded, never treated as a sealing failure.
                if response.receipt_id != staged.payload_sha256 {
                    report.receipt_id_mismatch += 1;
                }
                if config.pubkey_hex.is_some() {
                    tracing::warn!(
                        "firma no verificable offline: el gateway firma domain+canonical(receipt) y no devuelve el receipt"
                    );
                }
                let response_json = serde_json::to_string(&response)?;
                store.mark_posted(
                    &staged.cook_session_id,
                    staged.kind_code,
                    &response.receipt_id,
                    &response_json,
                )?;
                report.posted += 1;
            }
            Err(error) => match &error {
                SealError::InvalidPayload(detail) => {
                    let lowered = detail.to_lowercase();
                    let duplicate = lowered.contains("already")
                        || lowered.contains("duplicate")
                        || lowered.contains("replay");
                    if duplicate {
                        store.mark_duplicate(&staged.cook_session_id, staged.kind_code, detail)?;
                        report.duplicates_remote += 1;
                    } else {
                        store.mark_failed(&staged.cook_session_id, staged.kind_code, detail)?;
                        report.rejected_400 += 1;
                    }
                }
                SealError::AlreadyAttested => {
                    store.mark_duplicate(
                        &staged.cook_session_id,
                        staged.kind_code,
                        "409 already attested",
                    )?;
                    report.duplicates_remote += 1;
                }
                SealError::NotSealed | SealError::SidecarUnavailable(_) => {
                    store.mark_failed(
                        &staged.cook_session_id,
                        staged.kind_code,
                        &error.to_string(),
                    )?;
                    report.failed_not_sealed += 1;
                    if fail_fast {
                        return Err(AttestError::Store("NexusZT no sella: fail-closed".into()));
                    }
                }
                SealError::Network(_) | SealError::Unexpected(_, _) => {
                    store.mark_failed(
                        &staged.cook_session_id,
                        staged.kind_code,
                        &error.to_string(),
                    )?;
                    report.failed_other += 1;
                }
            },
        }
    }

    let stats = store.stats();
    report.pending_after = stats.staged + stats.failed;
    report.ok = report.failed_not_sealed == 0
        && report.rejected_400 == 0
        && report.failed_other == 0
        && (post.is_none() || report.pending_after == 0);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use corpus_extract::kinds::ReceiptKind;
    use corpus_extract::types::{SafetyVerdict, SessionFacts, StageSeed};

    use super::execute;
    use crate::store::AttestationStore;

    fn seed() -> StageSeed {
        StageSeed {
            recipe_ref_sha256: "a".repeat(64),
            temp_interna_min_c: 74,
            ccp_results_bitfield: 3,
            allergen_flags_bitfield: 4,
            vulnerable_group_flags_bitfield: 0,
            verdict: SafetyVerdict::Caution,
        }
    }

    fn session() -> SessionFacts {
        SessionFacts {
            recipe_ref_sha256: "a".repeat(64),
            cook_session_id: "0190f3a0-7c1e-7c3a-9d0e-1a2b3c4d5e6f".into(),
            household_id: "0190f3a0-8d2e-7c3a-9d0e-1a2b3c4d5e6f".into(),
            evaluated_at_epoch_s: 1_798_000_000,
            completed_at_epoch_s: Some(1_798_003_600),
            feedback_rating_centistars: Some(450),
            constraints_fresh_hash: "b".repeat(64),
            fact_source: "sazn-server-db-export".into(),
        }
    }

    #[tokio::test]
    async fn dry_run_stages_and_second_run_is_anti_replay() {
        let dir = std::env::temp_dir().join("sazn-attest-pipeline-test");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("store.jsonl");
        std::fs::remove_file(&path).ok();
        let mut store = AttestationStore::open(&path).unwrap_or_else(|_| unreachable!());
        let first = execute(
            &[seed()],
            &[session()],
            &mut store,
            ReceiptKind::SafetyEvaluation,
            None,
            false,
        )
        .await
        .unwrap_or_else(|_| unreachable!());
        assert_eq!(first.staged, 1);
        assert!(first.ok);
        let second = execute(
            &[seed()],
            &[session()],
            &mut store,
            ReceiptKind::SafetyEvaluation,
            None,
            false,
        )
        .await
        .unwrap_or_else(|_| unreachable!());
        assert_eq!(second.already_attested, 1);
        assert_eq!(second.staged, 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn unmatched_sessions_are_skipped() {
        let dir = std::env::temp_dir().join("sazn-attest-pipeline-test-2");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("store.jsonl");
        std::fs::remove_file(&path).ok();
        let mut store = AttestationStore::open(&path).unwrap_or_else(|_| unreachable!());
        let mut facts = session();
        facts.recipe_ref_sha256 = "c".repeat(64);
        let report = execute(
            &[seed()],
            &[facts],
            &mut store,
            ReceiptKind::SafetyEvaluation,
            None,
            false,
        )
        .await
        .unwrap_or_else(|_| unreachable!());
        assert_eq!(report.matched_sessions, 0);
        assert_eq!(report.staged, 0);
        std::fs::remove_dir_all(&dir).ok();
    }
}
