//! The safety attestation: what the trust layer chains and what a third party
//! verifies.
//!
//! An attestation carries hashes, versions, a timestamp and counters only:
//! never a member name, an allergen or a free-form reason. Every number is an
//! integer (`i64`, `u64`, `u8`), so the payload always passes `NexusZT`'s
//! `canonical_strict`, which rejects floats.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Byte length of every hash field in an attestation.
pub const HASH_LEN: usize = 32;

/// Counters of member verdicts.
///
/// No member identity, allergen or reason travels in a tally: only how many
/// members fell in each of the three states. A tally is suppressed before
/// sharing outside the household when its k-anonymity group is too small
/// (RS-30); that decision belongs to the server, not to this crate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyTally {
    /// Members whose verdict is `Safe`.
    pub members_safe: u8,
    /// Members whose verdict is `Warning`.
    pub members_warning: u8,
    /// Members whose verdict is `Unknown`.
    pub members_unknown: u8,
}

impl SafetyTally {
    /// Creates a tally from the three counters.
    #[must_use]
    pub const fn new(members_safe: u8, members_warning: u8, members_unknown: u8) -> Self {
        Self {
            members_safe,
            members_warning,
            members_unknown,
        }
    }

    /// Total members covered by the tally.
    #[must_use]
    pub fn total(self) -> u16 {
        u16::from(self.members_safe)
            + u16::from(self.members_warning)
            + u16::from(self.members_unknown)
    }
}

/// What the trust layer chains: hashes, versions, a timestamp and counters.
///
/// `result_hash` commits to the complete evaluation the owner received,
/// `recipe_checksum` to the normalized recipe input, and `household_ref` to
/// `SHA-256(household id || per-user salt)` so the household id itself never
/// travels. The client re-renders the verdict from its own signed evaluation;
/// this attestation is the chained proof that it happened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyAttestation {
    /// SHA-256 of the complete evaluation result.
    pub result_hash: [u8; HASH_LEN],
    /// SHA-256 of the normalized recipe input.
    pub recipe_checksum: [u8; HASH_LEN],
    /// SHA-256(household id || per-user salt); never the household id itself.
    pub household_ref: [u8; HASH_LEN],
    /// Semantic version of the safety engine that produced the verdict.
    pub engine_version: String,
    /// Semantic version of the knowledge base used to resolve ingredients.
    pub knowledge_version: String,
    /// Evaluation timestamp, seconds since the Unix epoch.
    pub evaluated_at_epoch_s: i64,
    /// Member counters without per-member data.
    pub tally: SafetyTally,
}

/// Why an attestation could not be built or canonicalized.
#[derive(Debug, thiserror::Error)]
pub enum AttestError {
    /// The engine version is empty: a verifier could not detect a stale cache.
    #[error("engine_version must not be empty")]
    EmptyEngineVersion,
    /// The knowledge version is empty.
    #[error("knowledge_version must not be empty")]
    EmptyKnowledgeVersion,
    /// A negative epoch timestamp is not a valid evaluation time.
    #[error("evaluated_at_epoch_s must not be negative")]
    NegativeTimestamp,
    /// The canonical bytes were not valid UTF-8 (cannot happen for JSON).
    #[error("canonical JSON is not valid UTF-8")]
    NotUtf8,
    /// `NexusZT`'s canonicalization rejected the payload.
    #[error(transparent)]
    Canonical(#[from] nexus_acp::ReceiptError),
    /// The attestation could not be serialized.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl SafetyAttestation {
    /// Builds an attestation, rejecting empty versions and a negative timestamp.
    ///
    /// # Errors
    ///
    /// Returns [`AttestError`] if a version is empty or the timestamp is
    /// negative: a verifier must never accept an attestation it cannot date or
    /// version-check.
    pub fn new(
        result_hash: [u8; HASH_LEN],
        recipe_checksum: [u8; HASH_LEN],
        household_ref: [u8; HASH_LEN],
        engine_version: impl Into<String>,
        knowledge_version: impl Into<String>,
        evaluated_at_epoch_s: i64,
        tally: SafetyTally,
    ) -> Result<Self, AttestError> {
        let engine_version = engine_version.into();
        let knowledge_version = knowledge_version.into();
        if engine_version.is_empty() {
            return Err(AttestError::EmptyEngineVersion);
        }
        if knowledge_version.is_empty() {
            return Err(AttestError::EmptyKnowledgeVersion);
        }
        if evaluated_at_epoch_s < 0 {
            return Err(AttestError::NegativeTimestamp);
        }
        Ok(Self {
            result_hash,
            recipe_checksum,
            household_ref,
            engine_version,
            knowledge_version,
            evaluated_at_epoch_s,
            tally,
        })
    }

    /// The attestation as a JSON value.
    ///
    /// # Errors
    ///
    /// Returns [`AttestError::Json`] if the attestation cannot be serialized.
    pub fn to_value(&self) -> Result<serde_json::Value, AttestError> {
        Ok(serde_json::to_value(self)?)
    }

    /// Canonical JSON bytes: sorted keys, no whitespace, integers only.
    ///
    /// # Errors
    ///
    /// Returns [`AttestError`] if the attestation cannot be serialized or
    /// canonicalized (a float would be rejected by `canonical_strict`).
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, AttestError> {
        Ok(nexus_acp::canonical_strict(&self.to_value()?)?)
    }

    /// Canonical JSON as UTF-8 text.
    ///
    /// # Errors
    ///
    /// Returns [`AttestError`] under the same conditions as
    /// [`Self::canonical_bytes`].
    pub fn canonical_json(&self) -> Result<String, AttestError> {
        let bytes = self.canonical_bytes()?;
        String::from_utf8(bytes).map_err(|_| AttestError::NotUtf8)
    }
}

/// SHA-256 of `bytes`, as raw 32 bytes.
#[must_use]
pub fn sha256(bytes: &[u8]) -> [u8; HASH_LEN] {
    let digest = Sha256::digest(bytes);
    let mut hash = [0u8; HASH_LEN];
    hash.copy_from_slice(digest.as_slice());
    hash
}

/// Household reference: `SHA-256(household_id || salt)`.
///
/// The salt is per user and never leaves the server, so the reference cannot
/// be reversed into a household id by someone reading the receipt log.
#[must_use]
pub fn household_ref(household_id: &[u8], salt: &[u8]) -> [u8; HASH_LEN] {
    let mut hasher = Sha256::new();
    hasher.update(household_id);
    hasher.update(salt);
    let digest = hasher.finalize();
    let mut hash = [0u8; HASH_LEN];
    hash.copy_from_slice(digest.as_slice());
    hash
}

#[cfg(test)]
mod tests {
    use super::{household_ref, sha256, AttestError, SafetyAttestation, SafetyTally};

    fn attestation() -> SafetyAttestation {
        SafetyAttestation::new(
            [7; 32],
            [8; 32],
            [9; 32],
            "0.1.0",
            "0.4.0",
            1_700_000_000,
            SafetyTally::new(1, 2, 0),
        )
        .unwrap_or_else(|err| unreachable!("fixture must be valid: {err}"))
    }

    #[test]
    fn canonical_json_is_sorted_compact_and_integer_only() {
        let json = attestation()
            .canonical_json()
            .unwrap_or_else(|err| unreachable!("fixture must canonicalize: {err}"));
        // Sorted keys: engine_version < evaluated_at_epoch_s < household_ref ...
        let keys = [
            "\"engine_version\"",
            "\"evaluated_at_epoch_s\"",
            "\"household_ref\"",
            "\"knowledge_version\"",
            "\"recipe_checksum\"",
            "\"result_hash\"",
            "\"tally\"",
        ];
        let mut last = 0;
        for key in keys {
            let Some(position) = json.find(key) else {
                unreachable!("missing key {key}: {json}");
            };
            assert!(position >= last, "keys are not sorted: {json}");
            last = position;
        }
        assert!(!json.contains(' '), "canonical JSON has whitespace: {json}");
        assert!(!json.contains('\n'), "canonical JSON has a newline: {json}");
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&json) else {
            unreachable!("canonical JSON parses: {json}");
        };
        crate::test_support::assert_integer_only(&value);
    }

    #[test]
    fn canonical_bytes_are_deterministic() {
        let (Ok(first), Ok(second)) = (
            attestation().canonical_bytes(),
            attestation().canonical_bytes(),
        ) else {
            unreachable!("fixture must canonicalize");
        };
        assert_eq!(first, second);
    }

    #[test]
    fn canonical_json_has_a_golden_value() {
        let json = attestation()
            .canonical_json()
            .unwrap_or_else(|err| unreachable!("fixture must canonicalize: {err}"));
        assert_eq!(json, GOLDEN);
    }

    #[test]
    fn empty_versions_and_negative_timestamps_are_rejected() {
        let tally = SafetyTally::default();
        assert!(matches!(
            SafetyAttestation::new([0; 32], [0; 32], [0; 32], "", "1", 0, tally),
            Err(AttestError::EmptyEngineVersion)
        ));
        assert!(matches!(
            SafetyAttestation::new([0; 32], [0; 32], [0; 32], "1", "", 0, tally),
            Err(AttestError::EmptyKnowledgeVersion)
        ));
        assert!(matches!(
            SafetyAttestation::new([0; 32], [0; 32], [0; 32], "1", "1", -1, tally),
            Err(AttestError::NegativeTimestamp)
        ));
    }

    #[test]
    fn hashes_are_sha256() {
        // Known vector: SHA-256("abc").
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(nexus_acp::encode_hex(&sha256(b"abc")), expected);
        let household = household_ref(b"household-1", b"salt");
        assert_eq!(household, sha256(b"household-1salt"));
    }

    #[test]
    fn tally_total_is_wide_enough() {
        assert_eq!(
            SafetyTally::new(u8::MAX, u8::MAX, u8::MAX).total(),
            3 * u16::from(u8::MAX)
        );
    }

    /// Exact canonical form of [`attestation`]: sorted keys, no whitespace.
    const GOLDEN: &str = concat!(
        r#"{"engine_version":"0.1.0","evaluated_at_epoch_s":1700000000,"#,
        r#""household_ref":[9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9],"#,
        r#""knowledge_version":"0.4.0","#,
        r#""recipe_checksum":[8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8,8],"#,
        r#""result_hash":[7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7,7],"#,
        r#""tally":{"members_safe":1,"members_unknown":0,"members_warning":2}}"#
    );
}
