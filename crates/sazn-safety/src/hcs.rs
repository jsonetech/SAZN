//! Household Constraint Solver, diagnostic phase.
//!
//! The resolution order is immutable: `Medical > Allergy > Intolerance > Diet >
//! Dislike > Preference`. This milestone implements phase 1 only: it reports
//! conflicts per member with their reason. It never invents substitutions; a
//! later phase resolves variants with verified KKG substitutions.

use alloc::vec::Vec;
use core::cmp::Reverse;

use sazn_kkg::Allergen;
use serde::{Deserialize, Serialize};

use crate::engine::IngredientFact;
use crate::verdict::{push_unique, SafetyReason};

/// How hard a household constraint is.
///
/// The declaration order is the resolution order, reversed: `Medical` is the
/// most severe. Never reorder the variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Taste only: likes and soft preferences.
    Preference,
    /// The member dislikes it.
    Dislike,
    /// A diet rule (vegetarian, vegan, ...).
    Diet,
    /// Intolerance (lactose, ...).
    Intolerance,
    /// Allergic reaction.
    Allergy,
    /// Medical condition (celiac disease, ...).
    Medical,
}

impl Severity {
    /// The immutable resolution order, most severe first.
    pub const RESOLUTION_ORDER: [Self; 6] = [
        Self::Medical,
        Self::Allergy,
        Self::Intolerance,
        Self::Diet,
        Self::Dislike,
        Self::Preference,
    ];

    /// Whether this severity is a restriction (not mere taste).
    ///
    /// Taste (`Preference`, `Dislike`) only orders; restrictions change the
    /// verdict.
    #[must_use]
    pub const fn is_restriction(self) -> bool {
        match self {
            Self::Preference | Self::Dislike => false,
            Self::Diet | Self::Intolerance | Self::Allergy | Self::Medical => true,
        }
    }

    /// Whether declared cross-contact traces must warn for this severity.
    ///
    /// SAFETY.md names `Allergy`; `Medical` is included because it outranks
    /// `Allergy` in the resolution order and must never be less protected.
    #[must_use]
    pub const fn warns_on_traces(self) -> bool {
        match self {
            Self::Allergy | Self::Medical => true,
            Self::Preference | Self::Dislike | Self::Diet | Self::Intolerance => false,
        }
    }
}

/// One restriction of one member against one allergen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberConstraint {
    /// How hard the restriction is.
    pub severity: Severity,
    /// The allergen it excludes.
    pub allergen: Allergen,
}

/// A household member and their constraints, identified by a hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HouseholdMember {
    /// Hash of the member identity; the alias never travels in an attestation.
    pub member_ref: [u8; 32],
    /// All constraints declared for this member.
    pub constraints: Vec<MemberConstraint>,
}

impl HouseholdMember {
    /// A member with no constraints.
    #[must_use]
    pub fn new(member_ref: [u8; 32]) -> Self {
        Self {
            member_ref,
            constraints: Vec::new(),
        }
    }

    /// Adds a constraint (builder style).
    #[must_use]
    pub fn with(mut self, severity: Severity, allergen: Allergen) -> Self {
        self.constraints
            .push(MemberConstraint { severity, allergen });
        self
    }
}

/// Phase-1 HCS output for one member: every conflict, most severe first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberDiagnosis {
    /// Hash of the member identity.
    pub member_ref: [u8; 32],
    /// Conflicts ordered by resolution order, then allergen, then ingredient.
    pub conflicts: Vec<SafetyReason>,
}

/// Returns the conflicts of every member against the recipe (phase 1:
/// diagnosis only, no substitutions).
#[must_use]
pub fn diagnose(
    members: &[HouseholdMember],
    ingredients: &[IngredientFact],
) -> Vec<MemberDiagnosis> {
    members
        .iter()
        .map(|member| MemberDiagnosis {
            member_ref: member.member_ref,
            conflicts: conflicts(member, ingredients),
        })
        .collect()
}

/// Every conflict between `member` constraints and `ingredients`, ordered,
/// with all six severities (taste included) for diagnosis.
pub(crate) fn conflicts(
    member: &HouseholdMember,
    ingredients: &[IngredientFact],
) -> Vec<SafetyReason> {
    let mut reasons = Vec::new();
    for fact in ingredients {
        for constraint in &member.constraints {
            if let Some(id) = fact.canonical_id {
                let carried = sazn_kkg::allergens_of(id).unwrap_or(&[]);
                if carried.contains(&constraint.allergen) {
                    push_unique(
                        &mut reasons,
                        SafetyReason::allergen_present(
                            id,
                            constraint.allergen,
                            constraint.severity,
                        ),
                    );
                }
            }
            if constraint.severity.warns_on_traces()
                && fact.may_contain_traces.contains(&constraint.allergen)
            {
                push_unique(
                    &mut reasons,
                    SafetyReason::may_contain_traces(
                        fact.canonical_id,
                        constraint.allergen,
                        constraint.severity,
                    ),
                );
            }
        }
    }
    reasons.sort_by_key(|reason| {
        (
            Reverse(reason.severity),
            reason.allergen,
            reason.ingredient,
            reason.code,
        )
    });
    reasons
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use sazn_core::num::ConfidenceBp;
    use sazn_kkg::Allergen;

    use super::{diagnose, HouseholdMember, Severity};
    use crate::engine::IngredientFact;
    use crate::verdict::SafetyReasonCode;

    const ANA: [u8; 32] = [1; 32];

    fn fact(name: &str) -> IngredientFact {
        IngredientFact::from_name(name, ConfidenceBp::CERTAIN)
    }

    #[test]
    fn resolution_order_is_most_severe_first() {
        let mut sorted = Severity::RESOLUTION_ORDER;
        sorted.sort();
        sorted.reverse();
        assert_eq!(sorted, Severity::RESOLUTION_ORDER);
    }

    #[test]
    fn restriction_and_trace_table_is_closed() {
        let cases: &[(Severity, bool, bool)] = &[
            (Severity::Preference, false, false),
            (Severity::Dislike, false, false),
            (Severity::Diet, true, false),
            (Severity::Intolerance, true, false),
            (Severity::Allergy, true, true),
            (Severity::Medical, true, true),
        ];
        for (severity, restriction, traces) in cases {
            assert_eq!(severity.is_restriction(), *restriction, "{severity:?}");
            assert_eq!(severity.warns_on_traces(), *traces, "{severity:?}");
        }
    }

    #[test]
    fn diagnosis_reports_gambas_for_ana() {
        let member = HouseholdMember::new(ANA).with(Severity::Allergy, Allergen::Crustaceans);
        let report = diagnose(&[member], &[fact("gambas"), fact("ajo")]);
        assert_eq!(report.len(), 1);
        let Some(diagnosis) = report.first() else {
            unreachable!("one member diagnosed");
        };
        assert_eq!(diagnosis.conflicts.len(), 1);
        let Some(conflict) = diagnosis.conflicts.first() else {
            unreachable!("gambas conflicts");
        };
        assert_eq!(conflict.code, SafetyReasonCode::AllergenPresent);
        assert_eq!(conflict.allergen, Some(Allergen::Crustaceans));
        assert_eq!(conflict.severity, Some(Severity::Allergy));
        assert_eq!(conflict.ingredient, sazn_kkg::resolve("gambas"));
    }

    #[test]
    fn diagnosis_orders_medical_before_allergy() {
        let member = HouseholdMember::new(ANA)
            .with(Severity::Allergy, Allergen::Crustaceans)
            .with(Severity::Medical, Allergen::Gluten);
        let report = diagnose(&[member], &[fact("gambas"), fact("harina de trigo")]);
        let Some(diagnosis) = report.first() else {
            unreachable!("one member diagnosed");
        };
        let severities: Vec<Option<Severity>> = diagnosis
            .conflicts
            .iter()
            .map(|reason| reason.severity)
            .collect();
        assert_eq!(
            severities,
            Vec::from([Some(Severity::Medical), Some(Severity::Allergy)])
        );
    }
}
