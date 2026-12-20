//! The verdict contract: what the server returns to the owning client.
//!
//! Shapes follow SAFETY.md §8: per-member verdicts with stable reason codes,
//! recipe-level sanity findings, versions and timestamp, and the qualitative
//! RTS label. Nothing here is a float and nothing is a free-form backend
//! message: the UI renders codes with i18n templates.

use alloc::string::String;
use alloc::vec::Vec;

use sazn_core::ids::CanonicalId;
use sazn_core::num::ConfidenceBp;
use sazn_kkg::Allergen;
use serde::{Deserialize, Serialize};

use crate::hcs::Severity;
use crate::sanity::SanityFinding;
use crate::status::SafetyStatus;

/// Stable machine code of a safety reason. The UI renders it with an i18n
/// template; the raw backend message never travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyReasonCode {
    /// One carried allergen matches a member constraint.
    AllergenPresent,
    /// Declared cross-contact traces match an allergy-grade constraint.
    MayContainTraces,
    /// The ingredient has no canonical id, or one absent from the ontology.
    UnresolvedIngredient,
    /// The ingredient confidence is below the safety threshold.
    LowConfidence,
    /// The recipe lists no ingredients.
    NoIngredients,
}

/// One piece of evidence behind a verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyReason {
    /// Kind of evidence.
    pub code: SafetyReasonCode,
    /// Canonical ingredient id, when the reason concerns one ingredient.
    pub ingredient: Option<CanonicalId>,
    /// EU allergen involved, when the reason concerns one.
    #[serde(with = "allergen_option")]
    pub allergen: Option<Allergen>,
    /// Member constraint severity that matched, when the reason comes from a
    /// constraint.
    pub severity: Option<Severity>,
}

impl SafetyReason {
    /// A carried allergen matched a member constraint.
    #[must_use]
    pub const fn allergen_present(
        ingredient: CanonicalId,
        allergen: Allergen,
        severity: Severity,
    ) -> Self {
        Self {
            code: SafetyReasonCode::AllergenPresent,
            ingredient: Some(ingredient),
            allergen: Some(allergen),
            severity: Some(severity),
        }
    }

    /// Declared traces matched an allergy-grade member constraint.
    #[must_use]
    pub const fn may_contain_traces(
        ingredient: Option<CanonicalId>,
        allergen: Allergen,
        severity: Severity,
    ) -> Self {
        Self {
            code: SafetyReasonCode::MayContainTraces,
            ingredient,
            allergen: Some(allergen),
            severity: Some(severity),
        }
    }

    /// The ingredient could not be mapped to the ontology.
    #[must_use]
    pub const fn unresolved_ingredient() -> Self {
        Self {
            code: SafetyReasonCode::UnresolvedIngredient,
            ingredient: None,
            allergen: None,
            severity: None,
        }
    }

    /// The ingredient confidence is below the threshold.
    #[must_use]
    pub const fn low_confidence(ingredient: Option<CanonicalId>) -> Self {
        Self {
            code: SafetyReasonCode::LowConfidence,
            ingredient,
            allergen: None,
            severity: None,
        }
    }

    /// The recipe lists no ingredients at all.
    #[must_use]
    pub const fn no_ingredients() -> Self {
        Self {
            code: SafetyReasonCode::NoIngredients,
            ingredient: None,
            allergen: None,
            severity: None,
        }
    }
}

/// Appends `reason` unless an equal one is already present.
pub(crate) fn push_unique(reasons: &mut Vec<SafetyReason>, reason: SafetyReason) {
    if !reasons.contains(&reason) {
        reasons.push(reason);
    }
}

/// Judgment for one member: status, weakest-link confidence and evidence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    /// Three-state outcome.
    pub status: SafetyStatus,
    /// Weakest-link confidence of the evaluated data, after sanity deltas.
    pub confidence_bp: ConfidenceBp,
    /// Evidence behind the status: proof gaps and conflicts by severity.
    pub reasons: Vec<SafetyReason>,
}

/// A member's verdict on the wire: the member hash plus the verdict fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberVerdict {
    /// Hash of the member identity; the alias never travels in an attestation.
    pub member_ref: [u8; 32],
    /// The verdict for this member, flattened on the wire.
    #[serde(flatten)]
    pub verdict: Verdict,
}

/// Qualitative recipe trust score. Never shown as a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RtsLabel {
    /// Every field at or above the threshold, no sanity warn/error, every
    /// ingredient recognized.
    Verified,
    /// Some field below the threshold or some sanity warn.
    Review,
    /// Critical fields missing or some sanity error.
    Incomplete,
}

/// Full evaluation payload for the owning client (SAFETY.md §8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyEvaluation {
    /// One verdict per household member.
    pub by_member: Vec<MemberVerdict>,
    /// Recipe-level sanity findings.
    pub recipe_findings: Vec<SanityFinding>,
    /// Evaluation timestamp, seconds since the Unix epoch.
    pub evaluated_at_epoch_s: i64,
    /// Semantic version of the engine that produced this evaluation.
    pub engine_version: String,
    /// Semantic version of the KKG used to resolve ingredients.
    pub knowledge_version: String,
    /// Qualitative trust label of the recipe data.
    pub rts: RtsLabel,
}

impl SafetyEvaluation {
    /// The status for the member identified by `member_ref`, if present.
    #[must_use]
    pub fn status_for(&self, member_ref: [u8; 32]) -> Option<SafetyStatus> {
        self.by_member
            .iter()
            .find(|member| member.member_ref == member_ref)
            .map(|member| member.verdict.status)
    }
}

/// Serde adapter for `Option<Allergen>`: the KKG enum is not serde itself, so
/// it travels as its stable ASCII code.
mod allergen_option {
    use sazn_kkg::Allergen;
    use serde::{Deserialize, Deserializer, Serializer};

    /// Serializes an allergen as its stable code, if present.
    // The `with` contract of serde fixes this signature: the field is
    // `Option<Allergen>` and it is passed by reference.
    #[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)]
    pub fn serialize<S: Serializer>(
        allergen: &Option<Allergen>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match allergen {
            Some(allergen) => serializer.serialize_some(allergen.code()),
            None => serializer.serialize_none(),
        }
    }

    /// Deserializes an allergen from its stable code.
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Allergen>, D::Error> {
        let code = Option::<&str>::deserialize(deserializer)?;
        match code {
            None => Ok(None),
            Some(code) => Allergen::ALL
                .into_iter()
                .find(|allergen| allergen.code() == code)
                .map(Some)
                .ok_or_else(|| serde::de::Error::custom("unknown allergen code")),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use sazn_core::ids::CanonicalId;
    use sazn_core::num::ConfidenceBp;
    use sazn_kkg::Allergen;

    use super::{MemberVerdict, SafetyReason, Verdict};
    use crate::hcs::Severity;
    use crate::status::SafetyStatus;

    #[test]
    fn member_verdict_serializes_flat_with_allergen_code() {
        let member = MemberVerdict {
            member_ref: [7; 32],
            verdict: Verdict {
                status: SafetyStatus::Warning,
                confidence_bp: ConfidenceBp::new(8_000).unwrap_or(ConfidenceBp::ZERO),
                reasons: vec![SafetyReason::allergen_present(
                    CanonicalId(443),
                    Allergen::Crustaceans,
                    Severity::Allergy,
                )],
            },
        };
        let Ok(json) = serde_json::to_string(&member) else {
            unreachable!("verdict must serialize");
        };
        assert!(json.contains("\"member_ref\""));
        assert!(json.contains("\"status\":\"warning\""));
        assert!(json.contains("\"allergen\":\"crustaceans\""));
        assert!(!json.contains("\"verdict\""));
        let Ok(back) = serde_json::from_str::<MemberVerdict>(&json) else {
            unreachable!("verdict must deserialize");
        };
        assert_eq!(&back, &member);
    }

    #[test]
    fn absent_allergen_round_trips_as_null() {
        let reason = SafetyReason::low_confidence(None);
        let Ok(json) = serde_json::to_string(&reason) else {
            unreachable!("reason must serialize");
        };
        assert!(json.contains("\"allergen\":null"));
        let Ok(back) = serde_json::from_str::<SafetyReason>(&json) else {
            unreachable!("reason must deserialize");
        };
        assert_eq!(back, reason);
    }
}
