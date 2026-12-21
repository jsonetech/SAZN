//! Client-safe safety DTOs: what the UI may display, never how to evaluate.
//!
//! The client never evaluates safety. It receives a verdict computed by the
//! server (or a cached, signature-verified one) and reflects it. When the
//! cached verdict is stale or was produced by another engine version, the
//! only allowed downgrade is to [`SafetyStatus::Unknown`]; nothing here can
//! ever upgrade a verdict to `Safe`.

use alloc::string::String;
use alloc::vec::Vec;

use sazn_core::num::ConfidenceBp;
use serde::{Deserialize, Serialize};

/// Three-state safety outcome for one household member.
///
/// Closed on purpose: every consumer matches all three variants, so a new
/// state breaks compilation instead of falling through a defensive `else`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyStatus {
    /// Verified: no restriction conflict and every ingredient resolved.
    Safe,
    /// A restriction conflict or declared traces: not for this member as-is.
    Warning,
    /// Not verifiable: missing, stale or low-confidence evaluation.
    Unknown,
}

impl SafetyStatus {
    /// Every variant, in display order.
    pub const ALL: [Self; 3] = [Self::Safe, Self::Warning, Self::Unknown];

    /// Stable ASCII code for i18n keys, CSS and logs.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Warning => "warning",
            Self::Unknown => "unknown",
        }
    }

    /// The more cautious of two statuses: `Warning` beats `Unknown` beats
    /// `Safe`. Used only to summarize a household; it never upgrades one.
    #[must_use]
    pub const fn worst(self, other: Self) -> Self {
        match (self.rank(), other.rank()) {
            (a, b) if a >= b => self,
            _ => other,
        }
    }

    /// Caution rank used by [`Self::worst`].
    const fn rank(self) -> u8 {
        match self {
            Self::Safe => 0,
            Self::Unknown => 1,
            Self::Warning => 2,
        }
    }
}

/// Stable machine code of one piece of evidence behind a verdict.
///
/// The UI renders it with an i18n template; the raw backend message never
/// travels to the client.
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

/// One display-safe piece of evidence behind a verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyReason {
    /// Kind of evidence.
    pub code: SafetyReasonCode,
    /// Stable allergen code (for example `crustaceans`), when one is involved.
    /// It is a code, never the secret ingredient-to-allergen table.
    pub allergen: Option<String>,
}

impl SafetyReason {
    /// Builds a reason without an allergen.
    #[must_use]
    pub const fn new(code: SafetyReasonCode) -> Self {
        Self {
            code,
            allergen: None,
        }
    }

    /// Builds a reason that names one allergen code.
    #[must_use]
    pub fn with_allergen(code: SafetyReasonCode, allergen: &str) -> Self {
        Self {
            code,
            allergen: Some(String::from(allergen)),
        }
    }
}

/// Freshness of a cached verdict, as the client can prove it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerdictFreshness {
    /// Inside the freshness window and same engine version.
    Fresh,
    /// Older than the window: the verdict must be shown as `Unknown`.
    Stale,
    /// Produced by a different engine version: shown as `Unknown`.
    EngineChanged,
}

impl VerdictFreshness {
    /// Stable ASCII code for i18n keys.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Stale => "stale",
            Self::EngineChanged => "engine_changed",
        }
    }
}

/// A member's verdict as the client displays it.
///
/// The alias is display data; it never travels inside an attestation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberVerdict {
    /// Alias of the member, for the UI only.
    pub member_alias: String,
    /// Pseudonymous reference of the household member this verdict was
    /// computed for (SAFETY.md section 8: a hash, never the account id in
    /// clear).
    ///
    /// It is what lets the server attribute a stored verdict to one member and
    /// recompute the set for the current household. `None` only appears in
    /// evaluations stored before member identity existed (the field defaults
    /// for compatibility); such an evaluation never verifies a Verified Cook.
    #[serde(default)]
    pub member_ref: Option<[u8; 32]>,
    /// Three-state outcome computed by the server.
    pub status: SafetyStatus,
    /// Weakest-link confidence of the evaluated data.
    pub confidence_bp: ConfidenceBp,
    /// Evidence behind the status.
    pub reasons: Vec<SafetyReason>,
}

impl MemberVerdict {
    /// Status allowed on screen: downgraded to `Unknown` when the cached
    /// verdict is stale or from another engine version. Never upgrades.
    #[must_use]
    pub const fn display_status(&self, freshness: VerdictFreshness) -> SafetyStatus {
        match freshness {
            VerdictFreshness::Fresh => self.status,
            VerdictFreshness::Stale | VerdictFreshness::EngineChanged => SafetyStatus::Unknown,
        }
    }

    /// Distinct reason codes, in first-seen order.
    #[must_use]
    pub fn reason_codes(&self) -> Vec<SafetyReasonCode> {
        let mut codes = Vec::new();
        for reason in &self.reasons {
            if !codes.contains(&reason.code) {
                codes.push(reason.code);
            }
        }
        codes
    }
}

/// Qualitative recipe trust score. Never shown as a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RtsLabel {
    /// Every field at or above the threshold and every ingredient recognized.
    Verified,
    /// Some field below the threshold: a human should review it.
    Review,
    /// Critical fields missing: not enough data to trust the recipe.
    Incomplete,
}

impl RtsLabel {
    /// Stable ASCII code for i18n keys.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Review => "review",
            Self::Incomplete => "incomplete",
        }
    }
}

/// The evaluation summary the client keeps for one recipe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyEvaluation {
    /// One verdict per household member.
    pub by_member: Vec<MemberVerdict>,
    /// Qualitative trust label of the recipe data.
    pub rts: RtsLabel,
    /// Freshness the cache layer could prove.
    pub freshness: VerdictFreshness,
    /// Evaluation timestamp, seconds since the Unix epoch.
    pub evaluated_at_epoch_s: i64,
    /// Semantic version of the engine that produced the evaluation.
    pub engine_version: String,
}

impl SafetyEvaluation {
    /// The most cautious status across members; `Unknown` when there is
    /// nothing trustworthy to show.
    #[must_use]
    pub fn household_status(&self) -> SafetyStatus {
        let mut status = SafetyStatus::Unknown;
        let mut first = true;
        for member in &self.by_member {
            status = if first {
                first = false;
                member.status
            } else {
                status.worst(member.status)
            };
        }
        status
    }

    /// Whether every evaluated member is `Safe` (empty is not safe).
    #[must_use]
    pub fn all_members_safe(&self) -> bool {
        !self.by_member.is_empty()
            && self
                .by_member
                .iter()
                .all(|member| member.status == SafetyStatus::Safe)
    }

    /// Whether the "Verified by SAZN" seal may be shown: RTS verified and
    /// every member safe. Anything else hides the seal.
    #[must_use]
    pub fn allows_seal(&self) -> bool {
        self.rts == RtsLabel::Verified && self.all_members_safe()
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use sazn_core::num::ConfidenceBp;

    use super::{
        MemberVerdict, RtsLabel, SafetyEvaluation, SafetyReason, SafetyReasonCode, SafetyStatus,
        VerdictFreshness,
    };
    fn member(alias: &str, status: SafetyStatus) -> MemberVerdict {
        MemberVerdict {
            member_alias: alias.into(),
            member_ref: Some([1; 32]),
            status,
            confidence_bp: ConfidenceBp::CERTAIN,
            reasons: vec![SafetyReason::new(SafetyReasonCode::UnresolvedIngredient)],
        }
    }

    #[test]
    fn warning_beats_unknown_beats_safe() {
        assert_eq!(
            SafetyStatus::Safe.worst(SafetyStatus::Unknown),
            SafetyStatus::Unknown
        );
        assert_eq!(
            SafetyStatus::Unknown.worst(SafetyStatus::Warning),
            SafetyStatus::Warning
        );
        assert_eq!(
            SafetyStatus::Safe.worst(SafetyStatus::Safe),
            SafetyStatus::Safe
        );
    }

    #[test]
    fn stale_or_changed_engine_only_downgrades() {
        let safe = member("Ana", SafetyStatus::Safe);
        assert_eq!(
            safe.display_status(VerdictFreshness::Fresh),
            SafetyStatus::Safe
        );
        assert_eq!(
            safe.display_status(VerdictFreshness::Stale),
            SafetyStatus::Unknown
        );
        assert_eq!(
            safe.display_status(VerdictFreshness::EngineChanged),
            SafetyStatus::Unknown
        );
        let warning = member("Luis", SafetyStatus::Warning);
        assert_eq!(
            warning.display_status(VerdictFreshness::Stale),
            SafetyStatus::Unknown
        );
    }

    #[test]
    fn household_status_is_the_worst_member() {
        let evaluation = SafetyEvaluation {
            by_member: vec![
                member("Ana", SafetyStatus::Safe),
                member("Luis", SafetyStatus::Warning),
                member("Marta", SafetyStatus::Unknown),
            ],
            rts: RtsLabel::Review,
            freshness: VerdictFreshness::Fresh,
            evaluated_at_epoch_s: 0,
            engine_version: "1.0.0".into(),
        };
        assert_eq!(evaluation.household_status(), SafetyStatus::Warning);
        assert!(!evaluation.all_members_safe());
        assert!(!evaluation.allows_seal());
    }

    #[test]
    fn empty_household_is_unknown_not_safe() {
        let evaluation = SafetyEvaluation {
            by_member: vec![],
            rts: RtsLabel::Verified,
            freshness: VerdictFreshness::Fresh,
            evaluated_at_epoch_s: 0,
            engine_version: "1.0.0".into(),
        };
        assert_eq!(evaluation.household_status(), SafetyStatus::Unknown);
        assert!(!evaluation.all_members_safe());
        assert!(!evaluation.allows_seal());
    }

    #[test]
    fn seal_requires_verified_rts_and_all_safe() {
        let mut evaluation = SafetyEvaluation {
            by_member: vec![member("Ana", SafetyStatus::Safe)],
            rts: RtsLabel::Verified,
            freshness: VerdictFreshness::Fresh,
            evaluated_at_epoch_s: 0,
            engine_version: "1.0.0".into(),
        };
        assert!(evaluation.allows_seal());
        evaluation.rts = RtsLabel::Review;
        assert!(!evaluation.allows_seal());
        evaluation.rts = RtsLabel::Verified;
        evaluation.by_member = vec![member("Ana", SafetyStatus::Unknown)];
        assert!(!evaluation.allows_seal());
    }

    #[test]
    fn reason_codes_are_deduplicated_in_order() {
        let verdict = MemberVerdict {
            member_alias: "Ana".into(),
            member_ref: Some([2; 32]),
            status: SafetyStatus::Warning,
            confidence_bp: ConfidenceBp::CERTAIN,
            reasons: vec![
                SafetyReason::with_allergen(SafetyReasonCode::AllergenPresent, "milk"),
                SafetyReason::new(SafetyReasonCode::LowConfidence),
                SafetyReason::with_allergen(SafetyReasonCode::AllergenPresent, "eggs"),
            ],
        };
        assert_eq!(
            verdict.reason_codes(),
            vec![
                SafetyReasonCode::AllergenPresent,
                SafetyReasonCode::LowConfidence
            ]
        );
    }

    #[test]
    fn member_ref_is_optional_for_stored_evaluations() {
        // Evaluations stored before member identity existed lack the field:
        // they still deserialize (the UI can show them) but carry no identity.
        let legacy = serde_json::json!({
            "member_alias": "Ana",
            "status": "safe",
            "confidence_bp": 10_000,
            "reasons": [],
        });
        let Ok(verdict) = serde_json::from_value::<MemberVerdict>(legacy) else {
            unreachable!("legacy verdict must deserialize");
        };
        assert_eq!(verdict.member_ref, None);
        // A verdict with identity round-trips it.
        let member = member("Ana", SafetyStatus::Safe);
        let Ok(json) = serde_json::to_string(&member) else {
            unreachable!("verdict must serialize");
        };
        assert!(json.contains("\"member_ref\""));
        let Ok(back) = serde_json::from_str::<MemberVerdict>(&json) else {
            unreachable!("verdict must deserialize");
        };
        assert_eq!(back, member);
    }

    #[test]
    fn statuses_and_labels_have_stable_codes() {
        assert_eq!(SafetyStatus::Safe.code(), "safe");
        assert_eq!(SafetyStatus::Warning.code(), "warning");
        assert_eq!(SafetyStatus::Unknown.code(), "unknown");
        assert_eq!(RtsLabel::Verified.code(), "verified");
        assert_eq!(RtsLabel::Review.code(), "review");
        assert_eq!(RtsLabel::Incomplete.code(), "incomplete");
        assert_eq!(VerdictFreshness::Fresh.code(), "fresh");
    }
}
