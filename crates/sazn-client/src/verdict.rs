//! Offline verification of cached safety verdicts (RS-03, TRUST.md §3).
//!
//! The client never evaluates safety: it caches the signed verdict the server
//! produced and, without a network, verifies the receipt against the embedded
//! trusted public key. A verdict older than the freshness window or produced by
//! another engine version only ever downgrades to `Unknown`; the cache can
//! never fabricate a `Safe`.

use sazn_core::ids::RecipeId;
use sazn_proto::{SafetyEvaluation, VerdictFreshness};
use sazn_receipt::{compute_kid, verify_signed_receipt, SignedReceipt};
use serde::{Deserialize, Serialize};

use crate::config::MAX_VERDICT_AGE_DAYS;
use crate::store::VerdictStore;

/// Seconds in one day.
const SECONDS_PER_DAY: i64 = 86_400;

/// The cached triple: the verdict to display, the signed receipt that proves it
/// and the id of the trusted key it was verified with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedReceipt {
    /// Verdict shown once the receipt verifies.
    pub verdict: SafetyEvaluation,
    /// Signed ACP receipt carrying the safety attestation.
    pub receipt: SignedReceipt,
    /// Key id (`kid`) of the trusted public key.
    pub pubkey_id: String,
}

impl CachedReceipt {
    /// Caches a verdict together with the id of the key that must verify it.
    #[must_use]
    pub fn new(
        verdict: SafetyEvaluation,
        receipt: SignedReceipt,
        trusted_pubkey: &[u8; 32],
    ) -> Self {
        Self {
            verdict,
            receipt,
            pubkey_id: compute_kid(trusted_pubkey),
        }
    }
}

/// Result of checking a cached verdict offline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CachedVerdict {
    /// Signature verified, same engine version and inside the freshness window.
    Verified {
        /// Verdict to display.
        evaluation: SafetyEvaluation,
        /// Age in whole days.
        age_days: u16,
    },
    /// Valid signature but expired or produced by another engine version.
    Stale,
    /// The cache does not verify: nothing is displayed.
    Invalid,
    /// Nothing cached for the recipe.
    Absent,
}

impl CachedVerdict {
    /// Freshness this check proves, for the display DTOs. Anything but a
    /// verified verdict displays as `Unknown`.
    #[must_use]
    pub fn freshness(&self) -> VerdictFreshness {
        match self {
            Self::Verified { .. } => VerdictFreshness::Fresh,
            Self::Stale | Self::Invalid | Self::Absent => VerdictFreshness::Stale,
        }
    }

    /// The verified verdict, or `None` when nothing trustworthy remains.
    #[must_use]
    pub fn verified_evaluation(&self) -> Option<&SafetyEvaluation> {
        match self {
            Self::Verified { evaluation, .. } => Some(evaluation),
            Self::Stale | Self::Invalid | Self::Absent => None,
        }
    }
}

/// Checks a cached verdict against the trusted key, the running engine version
/// and the freshness window from [`MAX_VERDICT_AGE_DAYS`].
///
/// The cached record is trusted only after its receipt verifies: the embedded
/// key must be `trusted_pubkey`, the signature and payload hash must be valid,
/// and the cached key id must be `trusted_pubkey`'s. The age and the engine
/// version come from the signed attestation, not from the display fields.
#[must_use]
pub fn check_cached(
    cached: &CachedReceipt,
    trusted_pubkey: &[u8; 32],
    now_epoch_s: i64,
    current_engine_version: &str,
) -> CachedVerdict {
    check_cached_with_max_age(
        cached,
        trusted_pubkey,
        now_epoch_s,
        current_engine_version,
        MAX_VERDICT_AGE_DAYS,
    )
}

/// Like [`check_cached`] with an explicit freshness window.
#[must_use]
pub fn check_cached_with_max_age(
    cached: &CachedReceipt,
    trusted_pubkey: &[u8; 32],
    now_epoch_s: i64,
    current_engine_version: &str,
    max_age_days: u16,
) -> CachedVerdict {
    if cached.pubkey_id != compute_kid(trusted_pubkey) {
        return CachedVerdict::Invalid;
    }
    let Ok(attestation) = verify_signed_receipt(&cached.receipt, trusted_pubkey) else {
        return CachedVerdict::Invalid;
    };
    // The displayed verdict must belong to the signed attestation; otherwise a
    // stale cache could show another engine's verdict under a valid receipt.
    if cached.verdict.engine_version != attestation.engine_version {
        return CachedVerdict::Invalid;
    }
    if attestation.engine_version != current_engine_version {
        return CachedVerdict::Stale;
    }
    let elapsed_s = now_epoch_s
        .saturating_sub(attestation.evaluated_at_epoch_s)
        .max(0);
    let age_days = u16::try_from(elapsed_s.div_euclid(SECONDS_PER_DAY)).unwrap_or(u16::MAX);
    if age_days > max_age_days {
        return CachedVerdict::Stale;
    }
    CachedVerdict::Verified {
        evaluation: cached.verdict.clone(),
        age_days,
    }
}

/// Verifies cached verdicts with the embedded trusted key and the running
/// engine version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerdictVerifier {
    trusted_pubkey: [u8; 32],
    engine_version: String,
}

impl VerdictVerifier {
    /// Verifier for the key embedded in the build and the client's engine
    /// version.
    #[must_use]
    pub fn new(trusted_pubkey: [u8; 32], engine_version: impl Into<String>) -> Self {
        Self {
            trusted_pubkey,
            engine_version: engine_version.into(),
        }
    }

    /// Checks one cached verdict at `now_epoch_s`.
    #[must_use]
    pub fn check(&self, cached: &CachedReceipt, now_epoch_s: i64) -> CachedVerdict {
        check_cached(
            cached,
            &self.trusted_pubkey,
            now_epoch_s,
            &self.engine_version,
        )
    }

    /// Loads the cached verdict of `recipe_id` and checks it.
    #[must_use]
    pub fn check_stored(
        &self,
        store: &dyn VerdictStore,
        recipe_id: RecipeId,
        now_epoch_s: i64,
    ) -> CachedVerdict {
        match store.load(recipe_id) {
            Some(cached) => self.check(&cached, now_epoch_s),
            None => CachedVerdict::Absent,
        }
    }
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::{Signer as _, SigningKey};
    use sazn_core::ids::RecipeId;
    use sazn_core::num::ConfidenceBp;
    use sazn_proto::{
        MemberVerdict, RtsLabel, SafetyEvaluation, SafetyReason, SafetyReasonCode, SafetyStatus,
        VerdictFreshness,
    };
    use sazn_receipt::{
        sign_receipt, ReceiptSigner, SafetyAttestation, SafetyReceiptPayload, SafetyTally,
        SignError, GENESIS_PREV_HASH,
    };

    use super::{
        check_cached, check_cached_with_max_age, CachedReceipt, CachedVerdict, VerdictVerifier,
    };
    use crate::store::{MemoryVerdictStore, VerdictStore};

    const TEST_SEED: [u8; 32] = [42; 32];
    const OTHER_SEED: [u8; 32] = [7; 32];
    const ENGINE: &str = "safety-0.1.0";
    const NOW: i64 = 1_700_000_000;
    const DAY: i64 = 86_400;

    struct TestSigner {
        key: SigningKey,
    }

    impl TestSigner {
        fn new(seed: [u8; 32]) -> Self {
            Self {
                key: SigningKey::from_bytes(&seed),
            }
        }

        fn public_key(&self) -> [u8; 32] {
            self.key.verifying_key().to_bytes()
        }
    }

    impl ReceiptSigner for TestSigner {
        fn kid(&self) -> String {
            sazn_receipt::compute_kid(&self.public_key())
        }

        fn public_key_bytes(&self) -> [u8; 32] {
            self.public_key()
        }

        fn sign(&self, payload: &[u8]) -> Result<Vec<u8>, SignError> {
            Ok(self.key.sign(payload).to_bytes().to_vec())
        }
    }

    fn evaluation(engine: &str, evaluated_at: i64, status: SafetyStatus) -> SafetyEvaluation {
        SafetyEvaluation {
            by_member: vec![MemberVerdict {
                member_alias: "Ana".to_owned(),
                member_ref: Some([1; 32]),
                status,
                confidence_bp: ConfidenceBp::CERTAIN,
                reasons: vec![SafetyReason::new(SafetyReasonCode::AllergenPresent)],
            }],
            rts: RtsLabel::Review,
            freshness: VerdictFreshness::Fresh,
            evaluated_at_epoch_s: evaluated_at,
            engine_version: engine.to_owned(),
        }
    }

    fn cached(engine: &str, evaluated_at: i64, status: SafetyStatus) -> (CachedReceipt, [u8; 32]) {
        let signer = TestSigner::new(TEST_SEED);
        let attestation = SafetyAttestation::new(
            [1; 32],
            [2; 32],
            [3; 32],
            engine,
            "kkg-0.4.0",
            evaluated_at,
            SafetyTally::new(2, 1, 0),
        )
        .unwrap_or_else(|err| unreachable!("fixture attestation must be valid: {err}"));
        let payload =
            SafetyReceiptPayload::new(signer.kid(), "session-1", 7, GENESIS_PREV_HASH, attestation);
        let receipt = sign_receipt(&signer, &payload)
            .unwrap_or_else(|err| unreachable!("fixture must sign: {err}"));
        let entry = CachedReceipt::new(
            evaluation(engine, evaluated_at, status),
            receipt,
            &signer.public_key(),
        );
        (entry, signer.public_key())
    }

    #[test]
    fn a_cached_verdict_verifies_offline_without_the_network() {
        let (entry, key) = cached(ENGINE, NOW - 2 * DAY, SafetyStatus::Warning);
        let checked = check_cached(&entry, &key, NOW, ENGINE);
        assert_eq!(
            checked,
            CachedVerdict::Verified {
                evaluation: entry.verdict.clone(),
                age_days: 2,
            }
        );
        assert_eq!(checked.freshness(), VerdictFreshness::Fresh);
        assert_eq!(checked.verified_evaluation(), Some(&entry.verdict));
    }

    #[test]
    fn the_seven_day_boundary_is_exact() {
        let (fresh, key) = cached(ENGINE, NOW - 7 * DAY, SafetyStatus::Safe);
        assert!(matches!(
            check_cached(&fresh, &key, NOW, ENGINE),
            CachedVerdict::Verified { age_days: 7, .. }
        ));
        let (stale, key) = cached(ENGINE, NOW - 8 * DAY, SafetyStatus::Safe);
        assert_eq!(
            check_cached(&stale, &key, NOW, ENGINE),
            CachedVerdict::Stale
        );
    }

    #[test]
    fn a_stale_verdict_only_downgrades_to_unknown() {
        let (entry, key) = cached(ENGINE, NOW - 9 * DAY, SafetyStatus::Safe);
        let checked = check_cached(&entry, &key, NOW, ENGINE);
        assert_eq!(checked, CachedVerdict::Stale);
        assert_eq!(checked.freshness(), VerdictFreshness::Stale);
        assert_eq!(checked.verified_evaluation(), None);
    }

    #[test]
    fn an_engine_version_change_downgrades_to_unknown() {
        let (entry, key) = cached(ENGINE, NOW - DAY, SafetyStatus::Safe);
        let checked = check_cached(&entry, &key, NOW, "safety-0.2.0");
        assert_eq!(checked, CachedVerdict::Stale);
        assert_eq!(checked.freshness(), VerdictFreshness::Stale);
        assert_eq!(checked.verified_evaluation(), None);
    }

    #[test]
    fn a_tampered_attestation_is_invalid() {
        let (mut entry, key) = cached(ENGINE, NOW - DAY, SafetyStatus::Safe);
        let Some(attestation) = entry.receipt.receipt.get_mut("attestation") else {
            unreachable!("fixture carries an attestation");
        };
        let Some(object) = attestation.as_object_mut() else {
            unreachable!("attestation is an object");
        };
        object.insert(
            "engine_version".to_owned(),
            serde_json::Value::String("9.9.9".to_owned()),
        );
        assert_eq!(
            check_cached(&entry, &key, NOW, ENGINE),
            CachedVerdict::Invalid
        );
    }

    #[test]
    fn a_tampered_tally_is_invalid() {
        let (mut entry, key) = cached(ENGINE, NOW - DAY, SafetyStatus::Safe);
        let Some(tally) = entry
            .receipt
            .receipt
            .get_mut("attestation")
            .and_then(|a| a.get_mut("tally"))
        else {
            unreachable!("fixture carries a tally");
        };
        let Some(object) = tally.as_object_mut() else {
            unreachable!("tally is an object");
        };
        object.insert("members_safe".to_owned(), serde_json::Value::from(0));
        assert_eq!(
            check_cached(&entry, &key, NOW, ENGINE),
            CachedVerdict::Invalid
        );
    }

    #[test]
    fn a_wrong_embedded_key_is_invalid() {
        let (entry, _) = cached(ENGINE, NOW - DAY, SafetyStatus::Safe);
        let other = TestSigner::new(OTHER_SEED).public_key();
        assert_eq!(
            check_cached(&entry, &other, NOW, ENGINE),
            CachedVerdict::Invalid
        );
    }

    #[test]
    fn a_cached_key_id_that_does_not_match_is_invalid() {
        let (mut entry, key) = cached(ENGINE, NOW - DAY, SafetyStatus::Safe);
        entry.pubkey_id = "0000000000000000".to_owned();
        assert_eq!(
            check_cached(&entry, &key, NOW, ENGINE),
            CachedVerdict::Invalid
        );
    }

    #[test]
    fn a_display_verdict_from_another_engine_is_invalid() {
        let (mut entry, key) = cached(ENGINE, NOW - DAY, SafetyStatus::Safe);
        entry.verdict.engine_version = "safety-0.9.9".to_owned();
        assert_eq!(
            check_cached(&entry, &key, NOW, ENGINE),
            CachedVerdict::Invalid
        );
    }

    #[test]
    fn a_future_timestamp_is_clamped_to_zero_age() {
        let (entry, key) = cached(ENGINE, NOW + DAY, SafetyStatus::Safe);
        assert!(matches!(
            check_cached(&entry, &key, NOW, ENGINE),
            CachedVerdict::Verified { age_days: 0, .. }
        ));
    }

    #[test]
    fn a_custom_window_is_respected() {
        let (entry, key) = cached(ENGINE, NOW - 3 * DAY, SafetyStatus::Safe);
        assert!(matches!(
            check_cached_with_max_age(&entry, &key, NOW, ENGINE, 3),
            CachedVerdict::Verified { age_days: 3, .. }
        ));
        assert_eq!(
            check_cached_with_max_age(&entry, &key, NOW, ENGINE, 2),
            CachedVerdict::Stale
        );
    }

    #[test]
    fn the_cache_round_trips_through_the_store_and_json() {
        let store = MemoryVerdictStore::new();
        let verifier = VerdictVerifier::new(TestSigner::new(TEST_SEED).public_key(), ENGINE);
        assert_eq!(
            verifier.check_stored(&store, RecipeId(7), NOW),
            CachedVerdict::Absent
        );

        let (entry, _) = cached(ENGINE, NOW - DAY, SafetyStatus::Warning);
        store.save(RecipeId(7), &entry);
        assert_eq!(store.len(), 1);
        assert_eq!(store.load(RecipeId(7)), Some(entry.clone()));
        assert!(matches!(
            verifier.check_stored(&store, RecipeId(7), NOW),
            CachedVerdict::Verified { age_days: 1, .. }
        ));

        let Ok(json) = serde_json::to_string(&entry) else {
            unreachable!("cached verdict must serialize");
        };
        let Ok(back) = serde_json::from_str::<CachedReceipt>(&json) else {
            unreachable!("cached verdict must deserialize");
        };
        assert_eq!(back, entry);

        store.clear(RecipeId(7));
        assert_eq!(store.load(RecipeId(7)), None);
        assert_eq!(
            verifier.check_stored(&store, RecipeId(7), NOW),
            CachedVerdict::Absent
        );
    }
}
