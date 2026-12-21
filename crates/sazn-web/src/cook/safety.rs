//! Household safety carried into Cook Mode (RS-27).
//!
//! The client never evaluates safety: this only reshapes the verdict the
//! server (or a verified cache) already produced, so the persistent pill can
//! show status, reasons and freshness without ever blocking the cook.

use std::sync::Arc;

use sazn_client::store::VerdictStore;
use sazn_client::verdict::{CachedVerdict, VerdictVerifier};
use sazn_core::ids::RecipeId;
use sazn_proto::{HouseholdSafety, SafetyEvaluation, SafetyReason, SafetyStatus, VerdictFreshness};

/// Safety shown by the persistent Cook Mode pill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CookSafety {
    /// Most cautious status across the household.
    pub status: SafetyStatus,
    /// Evidence behind a non-safe status, already display-safe.
    pub reasons: Vec<SafetyReason>,
    /// Freshness the cache could prove.
    pub freshness: VerdictFreshness,
}

impl CookSafety {
    /// Builds the pill data from the detail screen's safety inputs.
    #[must_use]
    pub fn new(household: Option<&HouseholdSafety>, evaluation: Option<&SafetyEvaluation>) -> Self {
        let status = household.map_or(SafetyStatus::Unknown, |household| household.status);
        let freshness =
            evaluation.map_or(VerdictFreshness::Fresh, |evaluation| evaluation.freshness);
        let mut reasons = Vec::new();
        if let Some(evaluation) = evaluation {
            for member in &evaluation.by_member {
                if member.status != SafetyStatus::Safe {
                    reasons.extend(member.reasons.iter().cloned());
                }
            }
        }
        Self {
            status,
            reasons,
            freshness,
        }
    }

    /// Builds the pill data from an offline cache check.
    ///
    /// Only a verified verdict keeps its status, and it is marked fresh
    /// because the check just proved signature, engine version and age.
    /// Stale, invalid or absent caches display `Unknown`; nothing here can
    /// upgrade a verdict to `Safe`.
    #[must_use]
    pub fn from_check(check: &CachedVerdict) -> Self {
        match check {
            CachedVerdict::Verified { evaluation, .. } => {
                let mut reasons = Vec::new();
                for member in &evaluation.by_member {
                    if member.status != SafetyStatus::Safe {
                        reasons.extend(member.reasons.iter().cloned());
                    }
                }
                Self {
                    status: evaluation.household_status(),
                    reasons,
                    freshness: VerdictFreshness::Fresh,
                }
            }
            CachedVerdict::Stale | CachedVerdict::Invalid | CachedVerdict::Absent => Self {
                status: SafetyStatus::Unknown,
                reasons: Vec::new(),
                freshness: VerdictFreshness::Stale,
            },
        }
    }

    /// Status allowed on screen: stale or engine-changed verdicts display as
    /// `Unknown`. Never upgrades a verdict.
    #[must_use]
    pub fn effective_status(&self) -> SafetyStatus {
        match self.freshness {
            VerdictFreshness::Fresh => self.status,
            VerdictFreshness::Stale | VerdictFreshness::EngineChanged => SafetyStatus::Unknown,
        }
    }
}

/// Inputs to verify a cached verdict on the Cook Mode screen: the embedded
/// trusted key with the running engine version, and the local verdict store.
pub struct OfflineSafety {
    /// Embedded key and engine version used to check cached verdicts.
    pub verifier: VerdictVerifier,
    /// Local store of signed verdicts (`IndexedDB` in the browser).
    pub store: Arc<dyn VerdictStore>,
}

impl OfflineSafety {
    /// Checks the cached verdict of `recipe_id` at `now_epoch_s`.
    #[must_use]
    pub fn check(&self, recipe_id: RecipeId, now_epoch_s: i64) -> CachedVerdict {
        self.verifier
            .check_stored(self.store.as_ref(), recipe_id, now_epoch_s)
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::num::ConfidenceBp;
    use sazn_proto::{
        HouseholdSafety, MemberVerdict, RtsLabel, SafetyEvaluation, SafetyReason, SafetyReasonCode,
        SafetyStatus, VerdictFreshness,
    };

    use super::CookSafety;
    use sazn_client::verdict::CachedVerdict;

    fn evaluation(status: SafetyStatus, freshness: VerdictFreshness) -> SafetyEvaluation {
        SafetyEvaluation {
            by_member: vec![MemberVerdict {
                member_alias: "Ana".into(),
                member_ref: Some([1; 32]),
                status,
                confidence_bp: ConfidenceBp::CERTAIN,
                reasons: vec![SafetyReason::with_allergen(
                    SafetyReasonCode::AllergenPresent,
                    "milk",
                )],
            }],
            rts: RtsLabel::Review,
            freshness,
            evaluated_at_epoch_s: 0,
            engine_version: "1.0.0".into(),
        }
    }

    #[test]
    fn pill_keeps_the_household_status_and_reasons() {
        let household = HouseholdSafety {
            status: SafetyStatus::Warning,
            safe_members: 2,
            total_members: 3,
        };
        let safety = CookSafety::new(
            Some(&household),
            Some(&evaluation(SafetyStatus::Warning, VerdictFreshness::Fresh)),
        );
        assert_eq!(safety.effective_status(), SafetyStatus::Warning);
        assert_eq!(safety.reasons.len(), 1);
    }

    #[test]
    fn stale_or_changed_verdicts_only_downgrade() {
        let household = HouseholdSafety {
            status: SafetyStatus::Safe,
            safe_members: 3,
            total_members: 3,
        };
        for freshness in [VerdictFreshness::Stale, VerdictFreshness::EngineChanged] {
            let safety = CookSafety::new(
                Some(&household),
                Some(&evaluation(SafetyStatus::Safe, freshness)),
            );
            assert_eq!(safety.effective_status(), SafetyStatus::Unknown);
        }
    }

    #[test]
    fn missing_data_is_unknown_never_safe() {
        let safety = CookSafety::new(None, None);
        assert_eq!(safety.effective_status(), SafetyStatus::Unknown);
        assert_eq!(safety.reasons, Vec::new());
    }

    #[test]
    fn safe_members_contribute_no_reasons() {
        let safety = CookSafety::new(
            None,
            Some(&evaluation(SafetyStatus::Safe, VerdictFreshness::Fresh)),
        );
        assert_eq!(safety.reasons, Vec::new());
    }

    #[test]
    fn a_verified_cache_keeps_its_status_and_marks_it_fresh() {
        let check = CachedVerdict::Verified {
            evaluation: evaluation(SafetyStatus::Warning, VerdictFreshness::Stale),
            age_days: 1,
        };
        let safety = CookSafety::from_check(&check);
        assert_eq!(safety.effective_status(), SafetyStatus::Warning);
        // The check just proved freshness; the cached display field is ignored.
        assert_eq!(safety.freshness, VerdictFreshness::Fresh);
        assert_eq!(safety.reasons.len(), 1);
    }

    #[test]
    fn unverified_caches_downgrade_to_unknown() {
        for check in [
            CachedVerdict::Stale,
            CachedVerdict::Invalid,
            CachedVerdict::Absent,
        ] {
            let safety = CookSafety::from_check(&check);
            assert_eq!(safety.effective_status(), SafetyStatus::Unknown);
            assert_eq!(safety.freshness, VerdictFreshness::Stale);
            assert_eq!(safety.reasons, Vec::new());
        }
    }
}
