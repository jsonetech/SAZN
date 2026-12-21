//! Static page fixtures for the SSR preview harness.
//!
//! Every value is a literal that mirrors what the product server would send;
//! nothing here touches a database, OIDC or the secret crates.

use sazn_core::ids::RecipeId;
use sazn_core::num::{CentiStars, ConfidenceBp, Seconds};
use sazn_core::quantity::{Culinary, Quantity};
use sazn_proto::{
    Difficulty, HouseholdSafety, Ingredient, MemberVerdict, RecipeDetail, RecipeMetadata,
    RecipeSummary, ReviewEligibility, ReviewSummary, RtsLabel, SafetyEvaluation, SafetyReason,
    SafetyReasonCode, SafetyStatus, ScalingHint, Step, VerdictFreshness,
};

use sazn_web::app::PageData;
use sazn_web::cook::{CookSafety, CookSession};

/// Wall clock shared by every fixture, seconds since the Unix epoch.
pub const NOW_EPOCH_S: i64 = 1_700_000_000;

/// Server reference of the recipe, the value the review form posts.
pub const RECIPE_REF: &str = "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60";

/// One saved recipe card.
fn recipe_summary(id: u64, title: &str, cuisine: &str) -> RecipeSummary {
    RecipeSummary {
        id: RecipeId(id),
        title: title.to_string(),
        summary: "Una receta de casa".to_string(),
        metadata: RecipeMetadata {
            total_minutes: 45,
            difficulty: Difficulty::Medium,
            cuisine: cuisine.to_string(),
            servings: 4,
        },
        vcr: 20,
        rating: CentiStars::new(420).ok(),
    }
}

/// Library page with two saved recipes; the screen filters them by `query`.
pub fn library_page(query: &str) -> PageData {
    PageData::Library {
        recipes: vec![
            recipe_summary(1, "Sopa de castañas", "catalana"),
            recipe_summary(2, "Pa amb tomàquet", "catalana"),
        ],
        query: query.to_string(),
    }
}

/// Recipe detail for `id`; `can_review` is the server-owned eligibility.
pub fn detail(id: u64, can_review: bool) -> RecipeDetail {
    RecipeDetail {
        summary: recipe_summary(id, "Crema catalana", "catalana"),
        ingredients: vec![
            Ingredient {
                name: "Leche".to_string(),
                quantity: Quantity::whole(500),
                culinary: Culinary::Millilitres,
                scaling: ScalingHint::Linear,
            },
            Ingredient {
                name: "Sal".to_string(),
                quantity: Quantity::whole(2),
                culinary: Culinary::Grams,
                scaling: ScalingHint::Seasoning,
            },
        ],
        steps: vec![Step {
            text: "Infusionar la leche".to_string(),
            timer: Some(Seconds::new(300)),
            temperature: None,
        }],
        household: Some(HouseholdSafety {
            status: SafetyStatus::Warning,
            safe_members: 2,
            total_members: 3,
        }),
        evaluation: Some(SafetyEvaluation {
            by_member: vec![MemberVerdict {
                member_alias: "Ana".to_string(),
                member_ref: Some([1; 32]),
                status: SafetyStatus::Warning,
                confidence_bp: ConfidenceBp::CERTAIN,
                reasons: vec![SafetyReason::with_allergen(
                    SafetyReasonCode::AllergenPresent,
                    "milk",
                )],
            }],
            rts: RtsLabel::Review,
            freshness: VerdictFreshness::Fresh,
            evaluated_at_epoch_s: NOW_EPOCH_S,
            engine_version: "1.0.0".to_string(),
        }),
        reviews: ReviewSummary {
            average: CentiStars::new(450).ok(),
            count: 2,
        },
        review: ReviewEligibility {
            recipe_ref: RECIPE_REF.to_string(),
            can_review,
        },
    }
}

/// Review screen for `id`; `can_review` gates the form exactly as the server.
pub fn review_page(id: u64, can_review: bool) -> PageData {
    let detail = detail(id, can_review);
    let summary = ReviewSummary {
        average: CentiStars::new(450).ok(),
        count: 2,
    };
    PageData::review(&detail, summary, Vec::new(), None)
}

/// Steps of the sample cook: three timed ones seed three concurrent timers.
fn cook_steps() -> Vec<Step> {
    vec![
        Step {
            text: "Sofríe la cebolla".to_string(),
            timer: Some(Seconds::new(300)),
            temperature: None,
        },
        Step {
            text: "Cuece a fuego lento".to_string(),
            timer: Some(Seconds::new(600)),
            temperature: None,
        },
        Step {
            text: "Reduce la salsa".to_string(),
            timer: Some(Seconds::new(90)),
            temperature: None,
        },
    ]
}

/// Ingredients of the sample cook.
fn cook_ingredients() -> Vec<Ingredient> {
    vec![Ingredient {
        name: "Leche".to_string(),
        quantity: Quantity::whole(500),
        culinary: Culinary::Millilitres,
        scaling: ScalingHint::Linear,
    }]
}

/// Safety shown by the persistent Cook Mode pill.
fn cook_safety() -> CookSafety {
    let household = HouseholdSafety {
        status: SafetyStatus::Warning,
        safe_members: 2,
        total_members: 3,
    };
    let evaluation = SafetyEvaluation {
        by_member: vec![MemberVerdict {
            member_alias: "Ana".to_string(),
            member_ref: Some([1; 32]),
            status: SafetyStatus::Warning,
            confidence_bp: ConfidenceBp::CERTAIN,
            reasons: vec![SafetyReason::with_allergen(
                SafetyReasonCode::AllergenPresent,
                "milk",
            )],
        }],
        rts: RtsLabel::Review,
        freshness: VerdictFreshness::Fresh,
        evaluated_at_epoch_s: NOW_EPOCH_S,
        engine_version: "1.0.0".to_string(),
    };
    CookSafety::new(Some(&household), Some(&evaluation))
}

/// Cook Mode for `id`: a started session with three timers, nothing resumable.
pub fn cook_page(id: u64) -> PageData {
    let steps = cook_steps();
    let session = CookSession::start(
        RecipeId(id),
        "Crema catalana".to_string(),
        4,
        &steps,
        1,
        NOW_EPOCH_S,
    );
    PageData::Cook {
        session,
        steps,
        ingredients: cook_ingredients(),
        safety: cook_safety(),
        now_epoch_s: NOW_EPOCH_S,
        resumable: None,
    }
}
