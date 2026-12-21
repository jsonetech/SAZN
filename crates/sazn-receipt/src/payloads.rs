//! Attestation payloads for every receipt kind.
//!
//! Two hard rules apply to every payload in this module:
//!
//! - **Integers or strings only.** `NexusZT`'s `canonical_strict` rejects any
//!   floating-point JSON number, so scaled values travel as integers
//!   (`CentiStars`, `MicroUsd`, basis points) and ratios as exact
//!   numerator/denominator pairs.
//! - **No boolean the client can assert.** Completion is never a
//!   `completed: true` field: the payload names the persisted session
//!   (`cook_session_id`) whose stored state implies it, and the server derives
//!   the completion instant (`completed_at_epoch_s`) from that row. The one
//!   boolean that remains ([`CookAlongAttestation::all_members_safe`]) is a
//!   server-computed safety snapshot, not a client claim; the signature is
//!   the server's.
//!
//! # Reconciliation with the handoff spec
//!
//! The spec proposed local `CentiStars`, `MicroUsd`, `ConfidenceBp` and
//! `OutOfRange` types. `sazn-core::num` already defines the first three
//! (`no_std`, integer-only, shared across the workspace), so this module
//! re-exports them instead of minting a second set of identical newtypes;
//! range errors are `sazn_core::quant::QuantError`. `sazn-core` is on the
//! receipt dependency allowlist (xtask arch rule 6), so the offline verifier
//! stays WASM-compilable. `ConfidenceBp::THRESHOLD` is a `u16` there (the
//! field is private and the constructor is not `const`), and
//! `CentiStars::SUBSTITUTION_THRESHOLD` becomes the free constant
//! [`SUBSTITUTION_THRESHOLD_CENTI`] for the same reason.
//!
//! The spec proposed `uuid::Uuid` for entity ids. `uuid` is not on that
//! allowlist, and the workspace `uuid` enables `v4`/`getrandom`, which needs a
//! platform shim on `wasm32-unknown-unknown`; the gate must not be weakened to
//! make something pass. [`OpaqueId`] keeps all 128 bits of the UUID without
//! the dependency: the server converts with
//! `Uuid::from_bytes(id.into_bytes())`.

use serde::{Deserialize, Serialize};

pub use sazn_core::num::{CentiStars, ConfidenceBp, MicroUsd};

/// Minimum rating for a verified substitution: 4.0 stars, in centi-stars.
///
/// The spec wrote `CentiStars::SUBSTITUTION_THRESHOLD`; `CentiStars` lives in
/// `sazn-core` with a private field and no `const` constructor, so the
/// threshold is a plain `u16` here.
pub const SUBSTITUTION_THRESHOLD_CENTI: u16 = 400;

/// A 16-byte opaque identifier: the raw bytes of a UUID.
///
/// It serializes as the integer array of its 16 bytes, the same convention
/// the hash fields of the safety attestation already use. See the module docs
/// for why this is not `uuid::Uuid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OpaqueId([u8; 16]);

impl OpaqueId {
    /// Wraps the 16 raw bytes.
    #[must_use]
    pub const fn new(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// The raw bytes, ready for `Uuid::from_bytes`.
    #[must_use]
    pub const fn into_bytes(self) -> [u8; 16] {
        self.0
    }
}

/// A verified cook. It carries **no `completed` or `feedback_present` flag**:
/// it names the session whose persisted state implies them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedCookAttestation {
    /// SHA-256 of the title plus the ordered canonical ingredients.
    pub recipe_checksum: [u8; 32],
    /// SHA-256(household id || per-user salt). Never the id in the clear.
    pub household_ref: [u8; 32],
    /// Links to the safety receipt that made this cook possible.
    pub safety_receipt_id: [u8; 32],
    /// The persisted session: `completed_at` and the rating live in its row.
    pub cook_session_id: OpaqueId,
    /// Copy of the completion instant the server DERIVED from that row.
    pub completed_at_epoch_s: i64,
    /// Semantic version of the engine that evaluated the recipe.
    pub engine_version: String,
    /// Semantic version of the knowledge base used for the evaluation.
    pub knowledge_version: String,
    /// The rating. Feedback presence is implied by this field existing.
    pub rating_centi: CentiStars,
}

/// Participation in a Cook-Along. One receipt per participant, not per
/// session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookAlongAttestation {
    /// The Cook-Along the participant completed.
    pub cookalong_id: OpaqueId,
    /// SHA-256 of the title plus the ordered canonical ingredients.
    pub recipe_checksum: [u8; 32],
    /// SHA-256(household id || per-user salt). Never the id in the clear.
    pub household_ref: [u8; 32],
    /// The persisted session whose row holds the completion state.
    pub cook_session_id: OpaqueId,
    /// Safety state at completion, computed by the server. It is not a
    /// judgment about the recipe, and it is not a client assertion: only the
    /// server signs.
    pub all_members_safe: bool,
    /// Completion instant, seconds since the Unix epoch.
    pub completed_at_epoch_s: i64,
    /// Semantic version of the engine that evaluated the recipe.
    pub engine_version: String,
}

/// Challenge win, measured by verified cooks. Never by votes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeWinnerAttestation {
    /// The challenge that closed.
    pub challenge_id: OpaqueId,
    /// SHA-256(household id || per-user salt). Never the id in the clear.
    pub household_ref: [u8; 32],
    /// Count of the household's Verified Cook receipts in the challenge.
    pub verified_cooks: u32,
    /// Sum of centi-stars; the average is computed when displayed, never
    /// stored as a float.
    pub rating_centi_sum: u64,
    /// Closing instant, seconds since the Unix epoch.
    pub closed_at_epoch_s: i64,
}

/// A substitution tried by at least two households. The threshold is applied
/// on the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubstitutionAttestation {
    /// SHA-256 of the title plus the ordered canonical ingredients.
    pub recipe_checksum: [u8; 32],
    /// Canonical ingredient id being replaced.
    pub from_canonical_id: u32,
    /// Canonical ingredient id used instead.
    pub to_canonical_id: u32,
    /// Exact ratio, no float: 100 g to 75 ml is expressed as 3/4.
    pub ratio_num: i64,
    /// Denominator of the exact ratio; zero is invalid.
    pub ratio_den: u32,
    /// Distinct households with a Verified Cook of this substitution.
    pub households_count: u32,
    /// Lowest rating among those households.
    pub rating_centi_min: CentiStars,
    /// Verification instant, seconds since the Unix epoch.
    pub verified_at_epoch_s: i64,
}

impl SubstitutionAttestation {
    /// Minimum distinct households for a verified substitution.
    pub const MIN_HOUSEHOLDS: u32 = 2;

    /// Rule from the brainstorming section 4.2: at least two households and
    /// a rating of 4.0 or more.
    #[must_use]
    pub const fn meets_threshold(&self) -> bool {
        self.households_count >= Self::MIN_HOUSEHOLDS
            && self.rating_centi_min.value() >= SUBSTITUTION_THRESHOLD_CENTI
    }
}

/// Heritage registration. It proves registration at T, not historical
/// authorship.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeritageAttestation {
    /// SHA-256 of the title plus the ordered canonical ingredients.
    pub recipe_checksum: [u8; 32],
    /// SHA-256(household id || per-user salt). Never the id in the clear.
    pub household_ref: [u8; 32],
    /// Year declared by the family. It is a claim, not a verified fact.
    pub declared_year: Option<u16>,
    /// Registration instant, seconds since the Unix epoch.
    pub registered_at_epoch_s: i64,
}

/// Asserted deletion. **The wording matters:** it proves SAZN asserted it at
/// T, not that the data vanished from backups and replicas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletionAttestation {
    /// SHA-256(uid || salt). Never the uid.
    pub account_ref: [u8; 32],
    /// Instant of the assertion, seconds since the Unix epoch.
    pub asserted_at_epoch_s: i64,
    /// Rows deleted from the primary database. It does not cover backups.
    pub rows_deleted: u64,
}

/// Certificate for a collective (B2B). The verdict is the engine's, not the
/// requester's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectiveCertificateAttestation {
    /// SHA-256 of the title plus the ordered canonical ingredients.
    pub recipe_checksum: [u8; 32],
    /// Hash of the collective, not its name.
    pub collective_ref: [u8; 32],
    /// Links to the safety receipt backing this certificate.
    pub safety_receipt_id: [u8; 32],
    /// Members evaluated for the collective.
    pub members_total: u32,
    /// Members whose verdict was `Safe`.
    pub members_safe: u32,
    /// Semantic version of the engine that evaluated the recipe.
    pub engine_version: String,
    /// Semantic version of the knowledge base used for the evaluation.
    pub knowledge_version: String,
    /// Issue instant, seconds since the Unix epoch.
    pub issued_at_epoch_s: i64,
}

#[cfg(test)]
mod tests {
    use core::fmt::Debug;

    use serde::de::DeserializeOwned;
    use serde::Serialize;

    use super::{
        CentiStars, ChallengeWinnerAttestation, CollectiveCertificateAttestation,
        CookAlongAttestation, DeletionAttestation, HeritageAttestation, OpaqueId,
        SubstitutionAttestation, VerifiedCookAttestation, SUBSTITUTION_THRESHOLD_CENTI,
    };

    /// Builds a rating, panicking only on an invalid fixture.
    fn rating(value: u16) -> CentiStars {
        match CentiStars::new(value) {
            Ok(rating) => rating,
            Err(_) => unreachable!("valid rating fixture"),
        }
    }

    /// Serializes `fixture`, deserializes it back and requires that
    /// `canonical_strict` accepts the integer-only JSON.
    fn round_trip_and_canonicalize<T>(fixture: &T)
    where
        T: Serialize + DeserializeOwned + PartialEq + Debug,
    {
        let Ok(value) = serde_json::to_value(fixture) else {
            unreachable!("fixture must serialize");
        };
        let Ok(back) = serde_json::from_value::<T>(value.clone()) else {
            unreachable!("fixture must deserialize");
        };
        assert_eq!(&back, fixture);
        let Ok(canonical) = nexus_acp::canonical_strict(&value) else {
            unreachable!("canonical_strict must accept the payload");
        };
        let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&canonical) else {
            unreachable!("canonical bytes are JSON");
        };
        crate::test_support::assert_integer_only(&parsed);
    }

    fn verified_cook() -> VerifiedCookAttestation {
        VerifiedCookAttestation {
            recipe_checksum: [1; 32],
            household_ref: [2; 32],
            safety_receipt_id: [3; 32],
            cook_session_id: OpaqueId::new([4; 16]),
            completed_at_epoch_s: 1_767_225_600,
            engine_version: "0.2.0".to_owned(),
            knowledge_version: "0.5.0".to_owned(),
            rating_centi: rating(420),
        }
    }

    fn cook_along() -> CookAlongAttestation {
        CookAlongAttestation {
            cookalong_id: OpaqueId::new([5; 16]),
            recipe_checksum: [6; 32],
            household_ref: [7; 32],
            cook_session_id: OpaqueId::new([8; 16]),
            all_members_safe: true,
            completed_at_epoch_s: 1_767_225_700,
            engine_version: "0.2.0".to_owned(),
        }
    }

    fn challenge_winner() -> ChallengeWinnerAttestation {
        ChallengeWinnerAttestation {
            challenge_id: OpaqueId::new([9; 16]),
            household_ref: [10; 32],
            verified_cooks: 3,
            rating_centi_sum: 1_260,
            closed_at_epoch_s: 1_767_225_800,
        }
    }

    fn substitution() -> SubstitutionAttestation {
        SubstitutionAttestation {
            recipe_checksum: [11; 32],
            from_canonical_id: 17,
            to_canonical_id: 23,
            ratio_num: 3,
            ratio_den: 4,
            households_count: 2,
            rating_centi_min: rating(SUBSTITUTION_THRESHOLD_CENTI),
            verified_at_epoch_s: 1_767_225_900,
        }
    }

    fn heritage() -> HeritageAttestation {
        HeritageAttestation {
            recipe_checksum: [12; 32],
            household_ref: [13; 32],
            declared_year: Some(1_950),
            registered_at_epoch_s: 1_767_226_000,
        }
    }

    fn deletion() -> DeletionAttestation {
        DeletionAttestation {
            account_ref: [14; 32],
            asserted_at_epoch_s: 1_767_226_100,
            rows_deleted: 42,
        }
    }

    fn collective_certificate() -> CollectiveCertificateAttestation {
        CollectiveCertificateAttestation {
            recipe_checksum: [15; 32],
            collective_ref: [16; 32],
            safety_receipt_id: [17; 32],
            members_total: 120,
            members_safe: 118,
            engine_version: "0.2.0".to_owned(),
            knowledge_version: "0.5.0".to_owned(),
            issued_at_epoch_s: 1_767_226_200,
        }
    }

    #[test]
    fn serde_round_trips_every_payload_through_canonical_strict() {
        round_trip_and_canonicalize(&verified_cook());
        round_trip_and_canonicalize(&cook_along());
        round_trip_and_canonicalize(&challenge_winner());
        round_trip_and_canonicalize(&substitution());
        round_trip_and_canonicalize(&heritage());
        round_trip_and_canonicalize(&deletion());
        round_trip_and_canonicalize(&collective_certificate());
    }

    #[test]
    fn heritage_without_a_declared_year_still_canonicalizes() {
        let mut fixture = heritage();
        fixture.declared_year = None;
        round_trip_and_canonicalize(&fixture);
    }

    #[test]
    fn substitution_threshold_is_exact() {
        let mut fixture = substitution();
        assert!(fixture.meets_threshold());
        fixture.rating_centi_min = rating(SUBSTITUTION_THRESHOLD_CENTI - 1);
        assert!(!fixture.meets_threshold());
        fixture.rating_centi_min = rating(500);
        fixture.households_count = SubstitutionAttestation::MIN_HOUSEHOLDS - 1;
        assert!(!fixture.meets_threshold());
    }

    #[test]
    fn out_of_range_ratings_are_rejected_on_deserialize() {
        assert!(serde_json::from_str::<CentiStars>("501").is_err());
        assert!(serde_json::from_str::<CentiStars>("500").is_ok());
    }

    #[test]
    fn opaque_id_round_trips_and_keeps_every_byte() {
        let id = OpaqueId::new([0xab; 16]);
        let Ok(json) = serde_json::to_value(id) else {
            unreachable!("an id must serialize");
        };
        let Ok(back) = serde_json::from_value::<OpaqueId>(json) else {
            unreachable!("an id must deserialize");
        };
        assert_eq!(back.into_bytes(), [0xab; 16]);
    }

    #[test]
    fn opaque_id_rejects_the_wrong_length() {
        assert!(serde_json::from_str::<OpaqueId>("[1,2,3]").is_err());
    }
}
