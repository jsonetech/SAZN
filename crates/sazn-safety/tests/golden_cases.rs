//! Golden safety cases from SAFETY.md §9, table-driven.

use sazn_core::num::ConfidenceBp;
use sazn_safety::{evaluate, Allergen, HouseholdMember, IngredientFact, SafetyStatus, Severity};

const ANA: [u8; 32] = [1; 32];

/// One golden case: ingredients as `(name, confidence, traces)`, member
/// constraints, and the expected member status and confidence.
struct GoldenCase {
    label: &'static str,
    ingredients: &'static [(&'static str, u16, &'static [Allergen])],
    constraints: &'static [(Severity, Allergen)],
    expected_status: SafetyStatus,
    expected_confidence_bp: u16,
}

const GOLDEN_CASES: &[GoldenCase] = &[
    GoldenCase {
        label: "gambas warn for a crustacean allergy",
        ingredients: &[("gambas", 9_500, &[])],
        constraints: &[(Severity::Allergy, Allergen::Crustaceans)],
        expected_status: SafetyStatus::Warning,
        expected_confidence_bp: 9_500,
    },
    GoldenCase {
        label: "gambas are safe for an unconstrained member",
        ingredients: &[("gambas", 9_500, &[])],
        constraints: &[],
        expected_status: SafetyStatus::Safe,
        expected_confidence_bp: 9_500,
    },
    GoldenCase {
        label: "unknown ingredient is Unknown",
        ingredients: &[("salsa secreta del abuelo", 9_500, &[])],
        constraints: &[],
        expected_status: SafetyStatus::Unknown,
        expected_confidence_bp: 9_500,
    },
    GoldenCase {
        label: "clearly safe recipe",
        ingredients: &[("arroz", 9_500, &[]), ("tomate", 9_500, &[])],
        constraints: &[],
        expected_status: SafetyStatus::Safe,
        expected_confidence_bp: 9_500,
    },
    GoldenCase {
        label: "exactly 7000 is Safe (threshold is inclusive)",
        ingredients: &[("arroz", 7_000, &[])],
        constraints: &[],
        expected_status: SafetyStatus::Safe,
        expected_confidence_bp: 7_000,
    },
    GoldenCase {
        label: "6999 is not Safe",
        ingredients: &[("arroz", 6_999, &[])],
        constraints: &[],
        expected_status: SafetyStatus::Unknown,
        expected_confidence_bp: 6_999,
    },
    GoldenCase {
        label: "may-contain traces warn for an allergy",
        ingredients: &[("arroz", 9_500, &[Allergen::Nuts])],
        constraints: &[(Severity::Allergy, Allergen::Nuts)],
        expected_status: SafetyStatus::Warning,
        expected_confidence_bp: 9_500,
    },
    GoldenCase {
        label: "may-contain traces do not warn for an intolerance",
        ingredients: &[("arroz", 9_500, &[Allergen::Nuts])],
        constraints: &[(Severity::Intolerance, Allergen::Nuts)],
        expected_status: SafetyStatus::Safe,
        expected_confidence_bp: 9_500,
    },
    GoldenCase {
        label: "diet restriction warns",
        ingredients: &[("gambas", 9_500, &[])],
        constraints: &[(Severity::Diet, Allergen::Crustaceans)],
        expected_status: SafetyStatus::Warning,
        expected_confidence_bp: 9_500,
    },
    GoldenCase {
        label: "dislike never alters the verdict",
        ingredients: &[("gambas", 9_500, &[])],
        constraints: &[(Severity::Dislike, Allergen::Crustaceans)],
        expected_status: SafetyStatus::Safe,
        expected_confidence_bp: 9_500,
    },
    GoldenCase {
        label: "medical constraint warns",
        ingredients: &[("harina de trigo", 9_500, &[])],
        constraints: &[(Severity::Medical, Allergen::Gluten)],
        expected_status: SafetyStatus::Warning,
        expected_confidence_bp: 9_500,
    },
    GoldenCase {
        label: "empty recipe is Unknown",
        ingredients: &[],
        constraints: &[],
        expected_status: SafetyStatus::Unknown,
        expected_confidence_bp: 0,
    },
];

fn confidence(value: u16) -> ConfidenceBp {
    ConfidenceBp::new(value).unwrap_or(ConfidenceBp::ZERO)
}

#[test]
fn golden_cases_hold() {
    for case in GOLDEN_CASES {
        let ingredients: Vec<IngredientFact> = case
            .ingredients
            .iter()
            .map(|(name, confidence_bp, traces)| {
                IngredientFact::from_name(name, confidence(*confidence_bp))
                    .with_traces(traces.to_vec())
            })
            .collect();
        let member = case.constraints.iter().fold(
            HouseholdMember::new(ANA),
            |member, &(severity, allergen)| member.with(severity, allergen),
        );
        let evaluation = evaluate(&ingredients, &[member], &[], 1_767_225_600);
        assert_eq!(
            evaluation.status_for(ANA),
            Some(case.expected_status),
            "{}",
            case.label
        );
        let Some(verdict) = evaluation.by_member.first() else {
            unreachable!("one member evaluated");
        };
        assert_eq!(
            verdict.verdict.confidence_bp.value(),
            case.expected_confidence_bp,
            "{}",
            case.label
        );
    }
}
