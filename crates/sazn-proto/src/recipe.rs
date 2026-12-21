//! Recipe DTOs the web client renders.
//!
//! Display data only. Allergen tables, confidence thresholds and the safety
//! engine never appear here; safety arrives already evaluated (see
//! [`crate::safety`]).

use alloc::string::String;
use alloc::vec::Vec;

pub use sazn_core::ids::RecipeId;
use sazn_core::num::{CentiStars, DeciCelsius, Seconds};
use sazn_core::quantity::{Culinary, Quantity};
use serde::{Deserialize, Serialize};

use crate::safety::SafetyEvaluation;
use crate::safety::SafetyStatus;

/// Difficulty rung shown in the recipe metadata line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    /// Few steps, forgiving timing.
    Easy,
    /// Some technique or careful timing.
    Medium,
    /// Precise timing or advanced technique.
    Hard,
}

impl Difficulty {
    /// Stable ASCII code for i18n keys.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Medium => "medium",
            Self::Hard => "hard",
        }
    }
}

/// Static metadata rendered as one zero-pill line
/// (`45 min · media · española · 4 raciones`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeMetadata {
    /// Total time in whole minutes.
    pub total_minutes: u32,
    /// Difficulty rung.
    pub difficulty: Difficulty,
    /// Cuisine name, already localized by the server.
    pub cuisine: String,
    /// Servings the stored quantities refer to.
    pub servings: u32,
}

/// How an ingredient reacts when servings change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScalingHint {
    /// Scales proportionally.
    Linear,
    /// Scales sub-linearly: salt, spices.
    Seasoning,
    /// Does not scale: processes and times.
    Fixed,
}

impl ScalingHint {
    /// Stable ASCII code for i18n keys.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Seasoning => "seasoning",
            Self::Fixed => "fixed",
        }
    }
}

/// One ingredient row with everything scaling needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ingredient {
    /// Display name.
    pub name: String,
    /// Quantity for [`RecipeMetadata::servings`].
    pub quantity: Quantity,
    /// Physical interpretation used when rounding.
    pub culinary: Culinary,
    /// How it reacts to a servings change.
    pub scaling: ScalingHint,
}

/// One preparation step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// Step text.
    pub text: String,
    /// Timer the step suggests, if any.
    pub timer: Option<Seconds>,
    /// Target temperature, if any.
    pub temperature: Option<DeciCelsius>,
}

/// Aggregate rating of a recipe. Always exact centi-stars, never a float.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewSummary {
    /// Average rating, absent when nothing was rated.
    pub average: Option<CentiStars>,
    /// Number of published reviews.
    pub count: u32,
}

/// One published review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    /// Alias of the reviewing household member.
    pub author_alias: String,
    /// Exact rating in centi-stars.
    pub rating: CentiStars,
    /// Review text.
    pub text: String,
    /// When the reviewer cooked it, seconds since the Unix epoch.
    pub cooked_at_epoch_s: i64,
}

/// A review the user is about to publish.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewDraft {
    /// Exact rating in centi-stars.
    pub rating: CentiStars,
    /// Review text.
    pub text: String,
}

impl ReviewDraft {
    /// Longest accepted review text, in bytes.
    ///
    /// The server enforces it (and stores it as the database check); the web
    /// form uses it as a `maxlength` hint, which counts characters and so is
    /// only an approximation for non-ASCII text.
    pub const MAX_TEXT_BYTES: usize = 2000;
}

/// Safety for the household that is viewing the recipe, evaluated with its
/// own constraints. Never derived from another household's cooks (RS-29).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HouseholdSafety {
    /// Most cautious status across members.
    pub status: SafetyStatus,
    /// Members for which the recipe is safe.
    pub safe_members: u16,
    /// Members in the household.
    pub total_members: u16,
}

/// Card-sized recipe for the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeSummary {
    /// Stable recipe id.
    pub id: RecipeId,
    /// Title shown in Fraunces.
    pub title: String,
    /// One-line description used by search.
    pub summary: String,
    /// Static metadata.
    pub metadata: RecipeMetadata,
    /// Verified cooks per recipe (VCR). A count, not a safety judgment.
    pub vcr: u32,
    /// Aggregate rating, when reviewed.
    pub rating: Option<CentiStars>,
}

/// Server-owned review eligibility of one recipe for the authenticated
/// account.
///
/// The UI renders the review form from this value and nothing else: local
/// cooking progress may be shown as a hint, but it can never turn the form on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewEligibility {
    /// Canonical server reference of the recipe, echoed by the review form.
    pub recipe_ref: String,
    /// The authenticated account has a Verified Cook of this recipe.
    pub can_review: bool,
}

/// Everything the recipe detail screen shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeDetail {
    /// Card-sized data.
    pub summary: RecipeSummary,
    /// Ingredient rows.
    pub ingredients: Vec<Ingredient>,
    /// Preparation steps.
    pub steps: Vec<Step>,
    /// Safety for the viewing household, when evaluated.
    pub household: Option<HouseholdSafety>,
    /// Per-member evaluation summary, when cached.
    pub evaluation: Option<SafetyEvaluation>,
    /// Aggregate reviews.
    pub reviews: ReviewSummary,
    /// Whether this account may review, computed by the server.
    pub review: ReviewEligibility,
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use sazn_core::ids::RecipeId;
    use sazn_core::num::{CentiStars, ConfidenceBp, DeciCelsius, Seconds};
    use sazn_core::quantity::{Culinary, Quantity};

    use super::{
        Difficulty, HouseholdSafety, Ingredient, RecipeDetail, RecipeMetadata, RecipeSummary,
        ReviewEligibility, ReviewSummary, ScalingHint, Step,
    };
    use crate::safety::{
        MemberVerdict, RtsLabel, SafetyEvaluation, SafetyStatus, VerdictFreshness,
    };

    fn sample_detail() -> RecipeDetail {
        RecipeDetail {
            summary: RecipeSummary {
                id: RecipeId(42),
                title: "Crema catalana".into(),
                summary: "Postre de yema con azúcar quemada".into(),
                metadata: RecipeMetadata {
                    total_minutes: 45,
                    difficulty: Difficulty::Medium,
                    cuisine: "catalana".into(),
                    servings: 4,
                },
                vcr: 20,
                rating: CentiStars::new(420).ok(),
            },
            ingredients: vec![Ingredient {
                name: "Leche".into(),
                quantity: Quantity::whole(500),
                culinary: Culinary::Millilitres,
                scaling: ScalingHint::Linear,
            }],
            steps: vec![Step {
                text: "Infusionar la leche".into(),
                timer: Some(Seconds::new(300)),
                temperature: Some(DeciCelsius::new(850)),
            }],
            household: Some(HouseholdSafety {
                status: SafetyStatus::Warning,
                safe_members: 2,
                total_members: 3,
            }),
            evaluation: Some(SafetyEvaluation {
                by_member: vec![MemberVerdict {
                    member_alias: "Ana".into(),
                    member_ref: Some([1; 32]),
                    status: SafetyStatus::Warning,
                    confidence_bp: ConfidenceBp::CERTAIN,
                    reasons: vec![],
                }],
                rts: RtsLabel::Review,
                freshness: VerdictFreshness::Stale,
                evaluated_at_epoch_s: 1_700_000_000,
                engine_version: "1.0.0".into(),
            }),
            reviews: ReviewSummary {
                average: CentiStars::new(450).ok(),
                count: 3,
            },
            review: ReviewEligibility {
                recipe_ref: "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60".into(),
                can_review: true,
            },
        }
    }

    #[test]
    fn recipe_detail_round_trips_through_json() {
        let detail = sample_detail();
        let Ok(json) = serde_json::to_string(&detail) else {
            unreachable!("detail must serialize");
        };
        assert!(json.contains("\"vcr\":20"));
        assert!(json.contains("\"can_review\":true"));
        let Ok(back) = serde_json::from_str::<RecipeDetail>(&json) else {
            unreachable!("detail must deserialize");
        };
        assert_eq!(back, detail);
    }
}
