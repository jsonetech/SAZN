//! Household safety carried into Cook Mode (RS-27).
//!
//! The client never evaluates safety: this only reshapes the verdict the
//! server (or a verified cache) already produced, so the persistent pill can
//! show status, reasons and freshness without ever blocking the cook.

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

#[cfg(test)]
mod tests {
    use sazn_core::num::ConfidenceBp;
    use sazn_proto::{
        HouseholdSafety, MemberVerdict, RtsLabel, SafetyEvaluation, SafetyReason, SafetyReasonCode,
        SafetyStatus, VerdictFreshness,
    };

    use super::CookSafety;

    fn evaluation(status: SafetyStatus, freshness: VerdictFreshness) -> SafetyEvaluation {
        SafetyEvaluation {
            by_member: vec![MemberVerdict {
                member_alias: "Ana".into(),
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
}
