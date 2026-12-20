//! The safety engine: ingredient facts in, per-member verdicts out.
//!
//! Golden rule: a verdict is never `Safe` when any ingredient is unresolved or
//! below the threshold; absent proof means `Unknown`, never `Safe` by default.

use alloc::string::String;
use alloc::vec::Vec;

use sazn_core::ids::CanonicalId;
use sazn_core::num::ConfidenceBp;
use sazn_kkg::Allergen;

use crate::confidence::apply_sanity;
use crate::hcs::{conflicts, HouseholdMember};
use crate::sanity::{FieldPath, SanityFinding, SanitySeverity};
use crate::status::SafetyStatus;
use crate::verdict::{
    push_unique, MemberVerdict, RtsLabel, SafetyEvaluation, SafetyReason, Verdict,
};

/// Semantic version of the engine, stored with every evaluation.
pub const ENGINE_VERSION: &str = concat!("safety-", env!("CARGO_PKG_VERSION"));

/// One ingredient as the safety engine sees it: resolved id, confidence,
/// traces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IngredientFact {
    /// Canonical KKG id, or `None` when the ontology did not recognize it.
    pub canonical_id: Option<CanonicalId>,
    /// Confidence of the parsed ingredient data, after source and evidence
    /// rules.
    pub confidence_bp: ConfidenceBp,
    /// Allergens the ingredient may contain through cross-contact (traces).
    pub may_contain_traces: Vec<Allergen>,
}

impl IngredientFact {
    /// Resolves `name` through the KKG with the given confidence.
    #[must_use]
    pub fn from_name(name: &str, confidence_bp: ConfidenceBp) -> Self {
        Self {
            canonical_id: sazn_kkg::resolve(name),
            confidence_bp,
            may_contain_traces: Vec::new(),
        }
    }

    /// An ingredient the ontology did not recognize.
    #[must_use]
    pub fn unresolved(confidence_bp: ConfidenceBp) -> Self {
        Self {
            canonical_id: None,
            confidence_bp,
            may_contain_traces: Vec::new(),
        }
    }

    /// Declares cross-contact traces (builder style).
    #[must_use]
    pub fn with_traces(mut self, traces: Vec<Allergen>) -> Self {
        self.may_contain_traces = traces;
        self
    }
}

/// Evaluates a recipe against every member of the household.
///
/// `findings` is the output of [`crate::sanity::run_sanity`] (or stored
/// findings): they lower confidence and the RTS label, and are echoed in the
/// evaluation.
#[must_use]
pub fn evaluate(
    ingredients: &[IngredientFact],
    members: &[HouseholdMember],
    findings: &[SanityFinding],
    evaluated_at_epoch_s: i64,
) -> SafetyEvaluation {
    let by_member: Vec<MemberVerdict> = members
        .iter()
        .map(|member| judge_member(member, ingredients, findings))
        .collect();
    SafetyEvaluation {
        by_member,
        recipe_findings: findings.to_vec(),
        evaluated_at_epoch_s,
        engine_version: String::from(ENGINE_VERSION),
        knowledge_version: String::from(sazn_kkg::KNOWLEDGE_VERSION),
        rts: rts_label(ingredients, findings),
    }
}

/// Verdict for one member.
///
/// Precedence: `Unknown` wins over `Warning` when any ingredient is unresolved
/// or below the threshold (SAFETY.md §2 lists `< 7000` and `canonical_id ==
/// None` under `Unknown`); the reasons still list every established conflict.
fn judge_member(
    member: &HouseholdMember,
    ingredients: &[IngredientFact],
    findings: &[SanityFinding],
) -> MemberVerdict {
    let mut reasons = Vec::new();
    let mut proof_complete = !ingredients.is_empty();
    let mut weakest = if ingredients.is_empty() {
        ConfidenceBp::ZERO
    } else {
        ConfidenceBp::CERTAIN
    };
    if ingredients.is_empty() {
        push_unique(&mut reasons, SafetyReason::no_ingredients());
    }
    for (index, fact) in ingredients.iter().enumerate() {
        let effective = adjusted_confidence(index, fact.confidence_bp, findings);
        weakest = weakest.min(effective);
        if !effective.is_verified() {
            proof_complete = false;
            push_unique(
                &mut reasons,
                SafetyReason::low_confidence(fact.canonical_id),
            );
        }
        match fact.canonical_id {
            None => {
                proof_complete = false;
                push_unique(&mut reasons, SafetyReason::unresolved_ingredient());
            }
            Some(id) => {
                if sazn_kkg::allergens_of(id).is_none() {
                    proof_complete = false;
                    push_unique(&mut reasons, SafetyReason::unresolved_ingredient());
                }
            }
        }
    }
    let weakest = findings
        .iter()
        .filter(|finding| !matches!(finding.field, FieldPath::Ingredient(_)))
        .fold(weakest, |confidence, finding| {
            apply_sanity(confidence, finding.severity)
        });
    let member_conflicts = conflicts(member, ingredients);
    let restricted = member_conflicts.iter().any(|reason| {
        reason
            .severity
            .is_some_and(crate::hcs::Severity::is_restriction)
    });
    for reason in member_conflicts {
        push_unique(&mut reasons, reason);
    }
    let status = if !proof_complete {
        SafetyStatus::Unknown
    } else if restricted {
        SafetyStatus::Warning
    } else {
        SafetyStatus::Safe
    };
    MemberVerdict {
        member_ref: member.member_ref,
        verdict: Verdict {
            status,
            confidence_bp: weakest,
            reasons,
        },
    }
}

/// Confidence of ingredient `index` after the findings that target it.
fn adjusted_confidence(
    index: usize,
    base: ConfidenceBp,
    findings: &[SanityFinding],
) -> ConfidenceBp {
    findings
        .iter()
        .filter(|finding| finding.field == FieldPath::Ingredient(index))
        .fold(base, |confidence, finding| {
            apply_sanity(confidence, finding.severity)
        })
}

/// Qualitative trust label of the recipe data (SAFETY.md §7).
fn rts_label(ingredients: &[IngredientFact], findings: &[SanityFinding]) -> RtsLabel {
    if ingredients.is_empty() {
        return RtsLabel::Incomplete;
    }
    let mut review = false;
    for finding in findings {
        match finding.severity {
            SanitySeverity::Ok => {}
            SanitySeverity::Warn => review = true,
            SanitySeverity::Error => return RtsLabel::Incomplete,
        }
    }
    for (index, fact) in ingredients.iter().enumerate() {
        if !adjusted_confidence(index, fact.confidence_bp, findings).is_verified() {
            review = true;
        }
        match fact.canonical_id {
            None => return RtsLabel::Incomplete,
            Some(id) => {
                if sazn_kkg::allergens_of(id).is_none() {
                    return RtsLabel::Incomplete;
                }
            }
        }
    }
    if review {
        RtsLabel::Review
    } else {
        RtsLabel::Verified
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use sazn_core::ids::CanonicalId;
    use sazn_core::num::ConfidenceBp;
    use sazn_kkg::Allergen;

    use super::{evaluate, IngredientFact};
    use crate::hcs::{HouseholdMember, Severity};
    use crate::sanity::{FieldPath, SanityCode, SanityFinding, SanitySeverity};
    use crate::status::SafetyStatus;
    use crate::verdict::RtsLabel;

    const ANA: [u8; 32] = [1; 32];
    const LUIS: [u8; 32] = [2; 32];

    fn confidence(value: u16) -> ConfidenceBp {
        ConfidenceBp::new(value).unwrap_or(ConfidenceBp::ZERO)
    }

    fn gambas() -> IngredientFact {
        IngredientFact::from_name("gambas", ConfidenceBp::CERTAIN)
    }

    #[test]
    fn gambas_are_warning_for_ana_and_safe_for_luis() {
        let ana = HouseholdMember::new(ANA).with(Severity::Allergy, Allergen::Crustaceans);
        let luis = HouseholdMember::new(LUIS);
        let evaluation = evaluate(
            &[
                gambas(),
                IngredientFact::from_name("ajo", ConfidenceBp::CERTAIN),
            ],
            &[ana, luis],
            &[],
            1_767_225_600,
        );
        assert_eq!(evaluation.status_for(ANA), Some(SafetyStatus::Warning));
        assert_eq!(evaluation.status_for(LUIS), Some(SafetyStatus::Safe));
        assert_eq!(evaluation.status_for([9; 32]), None);
        assert_eq!(evaluation.rts, RtsLabel::Verified);
    }

    #[test]
    fn unknown_ingredient_is_unknown() {
        let unresolved = IngredientFact::unresolved(ConfidenceBp::CERTAIN);
        let evaluation = evaluate(
            &[
                IngredientFact::from_name("salsa secreta del abuelo", ConfidenceBp::CERTAIN),
                unresolved,
            ],
            &[HouseholdMember::new(LUIS)],
            &[],
            0,
        );
        assert_eq!(evaluation.status_for(LUIS), Some(SafetyStatus::Unknown));
        assert_eq!(evaluation.rts, RtsLabel::Incomplete);
    }

    #[test]
    fn canonical_id_absent_from_ontology_is_unknown() {
        let fact = IngredientFact {
            canonical_id: Some(CanonicalId(u32::MAX)),
            confidence_bp: ConfidenceBp::CERTAIN,
            may_contain_traces: vec![],
        };
        let evaluation = evaluate(&[fact], &[HouseholdMember::new(LUIS)], &[], 0);
        assert_eq!(evaluation.status_for(LUIS), Some(SafetyStatus::Unknown));
    }

    #[test]
    fn exactly_threshold_is_safe_and_one_below_is_not() {
        let cases: &[(u16, SafetyStatus)] =
            &[(7_000, SafetyStatus::Safe), (6_999, SafetyStatus::Unknown)];
        for (confidence_bp, expected) in cases {
            let evaluation = evaluate(
                &[IngredientFact::from_name(
                    "arroz",
                    confidence(*confidence_bp),
                )],
                &[HouseholdMember::new(LUIS)],
                &[],
                0,
            );
            assert_eq!(
                evaluation.status_for(LUIS),
                Some(*expected),
                "{confidence_bp}"
            );
        }
    }

    #[test]
    fn preference_never_alters_the_verdict() {
        let member = HouseholdMember::new(ANA).with(Severity::Preference, Allergen::Crustaceans);
        let evaluation = evaluate(&[gambas()], &[member], &[], 0);
        assert_eq!(evaluation.status_for(ANA), Some(SafetyStatus::Safe));
    }

    #[test]
    fn traces_warn_for_allergy_severity() {
        let member = HouseholdMember::new(ANA).with(Severity::Allergy, Allergen::Nuts);
        let ingredient = IngredientFact::from_name("arroz", ConfidenceBp::CERTAIN)
            .with_traces(vec![Allergen::Nuts]);
        let evaluation = evaluate(&[ingredient], &[member], &[], 0);
        assert_eq!(evaluation.status_for(ANA), Some(SafetyStatus::Warning));
    }

    #[test]
    fn sanity_error_drops_confidence_below_threshold() {
        let findings = [SanityFinding {
            code: SanityCode::IncompatibleUnits,
            severity: SanitySeverity::Error,
            field: FieldPath::Ingredient(0),
        }];
        let evaluation = evaluate(
            &[IngredientFact::from_name("arroz", confidence(9_500))],
            &[HouseholdMember::new(LUIS)],
            &findings,
            0,
        );
        assert_eq!(evaluation.status_for(LUIS), Some(SafetyStatus::Unknown));
        assert_eq!(evaluation.rts, RtsLabel::Incomplete);
        let Some(member) = evaluation.by_member.first() else {
            unreachable!("one member evaluated");
        };
        assert_eq!(member.verdict.confidence_bp.value(), 6_500);
    }

    #[test]
    fn sanity_warn_keeps_safe_but_lowers_rts() {
        let findings = [SanityFinding {
            code: SanityCode::StepWithoutVerb,
            severity: SanitySeverity::Warn,
            field: FieldPath::Step(0),
        }];
        let evaluation = evaluate(
            &[IngredientFact::from_name("arroz", ConfidenceBp::CERTAIN)],
            &[HouseholdMember::new(LUIS)],
            &findings,
            0,
        );
        assert_eq!(evaluation.status_for(LUIS), Some(SafetyStatus::Safe));
        assert_eq!(evaluation.rts, RtsLabel::Review);
        let Some(member) = evaluation.by_member.first() else {
            unreachable!("one member evaluated");
        };
        assert_eq!(member.verdict.confidence_bp.value(), 8_500);
    }

    #[test]
    fn empty_recipe_is_unknown_for_every_member() {
        let evaluation = evaluate(&[], &[HouseholdMember::new(LUIS)], &[], 0);
        assert_eq!(evaluation.status_for(LUIS), Some(SafetyStatus::Unknown));
        assert_eq!(evaluation.rts, RtsLabel::Incomplete);
        let Some(member) = evaluation.by_member.first() else {
            unreachable!("one member evaluated");
        };
        assert_eq!(member.verdict.confidence_bp.value(), 0);
    }
}
