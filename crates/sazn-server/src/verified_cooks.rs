//! Verified Cooks: the server owns the fact that an account cooked a recipe.
//!
//! SOCIAL.md §1.2 defines a Verified Cook as `completed AND (every member
//! SAFE) AND feedback_present AND household`. The review gate (`POST
//! /api/reviews`, DESIGN A.5.3: only whoever has a Verified Cook may rate)
//! asks this module; the UI only renders the answer.
//!
//! What the server checks when it records one:
//!
//! - the caller is a member of the recipe's household
//!   (`household_members`, migration 0006). Membership is the access check,
//!   so a non-member gets the same `404` as a missing recipe and the answer
//!   never hints that it exists;
//! - the cook session named by the request belongs to the caller, matches the
//!   recipe, and is completed with feedback (both read from the stored
//!   session, never from the request body);
//! - the recipe belongs to a household (`recipes.household_id`), and the
//!   pseudonymous reference is derived from that household with the caller
//!   as per-user salt - never the id in clear;
//! - the stored safety evaluation exists and every member is `SAFE`
//!   ([`sazn_proto::SafetyEvaluation::all_members_safe`]), which excludes both
//!   `WARNING` and `UNKNOWN`, and it carries one verdict per current
//!   household member.
//!
//! What it cannot check yet, and why (documented, never silently trusted):
//!
//! - that the stored evaluation really describes this household's members at
//!   cook time: a verdict carries a member alias, not the account id, so only
//!   the member count is comparable. A member added or removed after the
//!   evaluation refuses the cook (count mismatch), but a same-size swap of
//!   members is undetectable, and the evaluation may predate other changes.
//!   Per-member identity needs the engine to store a member reference.
//!
//! The account link is what the server does own: a cook always belongs to the
//! authenticated caller, and the review gate only trusts rows of the caller.
//! The `completed` and `feedback_present` facts come from the caller's
//! persisted cook session ([`crate::cook_sessions`], migration 0005), the same
//! move that made the safety verdict and the review gate server facts.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use sazn_core::num::CentiStars;
use sazn_proto::ReviewEligibility;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::AppError;
use crate::state::AppState;

/// Machine-readable code of the review gate refusal.
pub const VERIFIED_COOK_REQUIRED: &str = "VERIFIED_COOK_REQUIRED";

/// Machine-readable code of a cook refused because the recipe has no
/// household.
pub const HOUSEHOLD_REQUIRED: &str = "HOUSEHOLD_REQUIRED";

/// Machine-readable code of a cook refused because the stored evaluation is
/// missing or not all-`SAFE`.
pub const SAFETY_NOT_VERIFIED: &str = "SAFETY_NOT_VERIFIED";

/// Machine-readable code of a cook refused because its session is not
/// completed with feedback.
pub const COOK_NOT_VERIFIED: &str = "COOK_NOT_VERIFIED";

/// Machine-readable code of a cook refused because its session was already
/// attested.
pub const COOK_ALREADY_ATTESTED: &str = "COOK_ALREADY_ATTESTED";

/// Domain separator of the household reference hash.
const HOUSEHOLD_REF_DOMAIN: &[u8] = b"sazn.household_ref.v1";

/// What the client sends when recording a cook.
///
/// It cannot claim anything: `completed` and `feedback_present` are read from
/// the named cook session, and the safety verdict from the stored evaluation.
#[derive(Debug, Clone, Deserialize)]
pub struct VerifiedCookRequest {
    /// Recipe that was cooked.
    pub recipe_id: Uuid,
    /// Persisted cook session the facts come from.
    pub cook_session_id: Uuid,
    /// Post-cook rating in centi-stars (`100` = one star, `500` = five).
    pub rating_centi: u16,
}

/// Confirmation of one recorded cook.
#[derive(Debug, Clone, Serialize)]
pub struct VerifiedCookResponse {
    /// Record UUID.
    pub id: Uuid,
    /// Recipe it attests.
    pub recipe_id: Uuid,
    /// The review gate is open for this account and recipe.
    pub can_review: bool,
}

/// Whether `uid` has a Verified Cook of `recipe_id`.
///
/// This is the review gate: it requires the full SOCIAL.md §1.2 conditions on
/// the stored row, so a half-recorded cook never unlocks a review.
///
/// # Errors
///
/// Returns [`AppError::Database`] when Postgres fails.
pub async fn has_verified_cook(
    pool: &PgPool,
    uid: &str,
    recipe_id: Uuid,
) -> Result<bool, AppError> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
           SELECT 1 FROM verified_cooks \
           WHERE uid = $1 AND recipe_id = $2 \
             AND completed AND all_members_safe AND feedback_present)",
    )
    .bind(uid)
    .bind(recipe_id)
    .fetch_one(pool)
    .await?;
    Ok(exists)
}

/// Server-owned review eligibility of `recipe_id` for `uid`.
///
/// The reference is the canonical UUID text of the recipe: the only recipe
/// identity the server has. `sazn-core`'s numeric `RecipeId` and
/// `recipes.id` have not converged yet (migration 0003's note).
///
/// # Errors
///
/// Returns [`AppError::Database`] when Postgres fails.
pub async fn review_eligibility(
    pool: &PgPool,
    uid: &str,
    recipe_id: Uuid,
) -> Result<ReviewEligibility, AppError> {
    Ok(ReviewEligibility {
        recipe_ref: recipe_id.to_string(),
        can_review: has_verified_cook(pool, uid, recipe_id).await?,
    })
}

/// Records one Verified Cook (`POST /api/verified-cooks`).
///
/// # Errors
///
/// Returns `400` for a malformed body or a rating out of range; `401` without
/// a valid token; `403` when the recipe has no household or its evaluation is
/// not all-`SAFE`; `404` when the account, the caller's recipe or the
/// caller's cook session does not exist; `409` when the session is not
/// completed with feedback or was already attested; and `503` when Postgres
/// is unreachable.
pub async fn create_verified_cook(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    payload: Result<Json<VerifiedCookRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<VerifiedCookResponse>), AppError> {
    let Json(request) = payload.map_err(|rejection| AppError::BadRequest {
        detail: rejection.body_text(),
    })?;
    let response = record(&state.db, &subject, &request).await?;
    tracing::info!(
        uid = %subject,
        recipe_id = %request.recipe_id,
        "verified cook recorded"
    );
    Ok((StatusCode::CREATED, Json(response)))
}

/// Stores one Verified Cook of `uid` and returns the confirmation.
///
/// # Errors
///
/// Returns [`AppError::BadRequest`] for a rating out of range,
/// [`AppError::Conflict`] when the named cook session is not completed with
/// feedback or was already attested, [`AppError::Forbidden`] when the recipe
/// has no household or the stored evaluation is not all-`SAFE` for every
/// member, [`AppError::NotFound`] when the account, the recipe (or the
/// caller's membership in its household) or the caller's session does not
/// exist, and [`AppError::Database`] when Postgres fails.
pub async fn record(
    pool: &PgPool,
    uid: &str,
    request: &VerifiedCookRequest,
) -> Result<VerifiedCookResponse, AppError> {
    let account_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE uid = $1)")
            .bind(uid)
            .fetch_one(pool)
            .await?;
    if !account_exists {
        return Err(AppError::NotFound);
    }
    let rating = CentiStars::new(request.rating_centi).map_err(|_| AppError::BadRequest {
        detail: format!(
            "rating_centi must be an integer between 0 and {}",
            CentiStars::MAX
        ),
    })?;
    let rating_centi = i16::try_from(rating.value()).map_err(|_| AppError::BadRequest {
        detail: "rating_centi does not fit the stored column".to_owned(),
    })?;
    let facts = session_facts(pool, uid, request).await?;
    if !facts.completed || !facts.feedback_present {
        return Err(AppError::Conflict {
            code: COOK_NOT_VERIFIED,
            detail: "the cook session must be completed with feedback: a Verified Cook \
                     is a finished cook with feedback"
                .to_owned(),
        });
    }
    // The recipe is addressable by any member of its household; membership
    // below is the access check, so a non-member gets the same 404 as a
    // missing recipe.
    let row = sqlx::query(
        "SELECT r.household_id, r.safety_evaluation, \
           (SELECT COUNT(*) FROM household_members m WHERE m.household_id = r.household_id) \
             AS household_members \
         FROM recipes r WHERE r.id = $1 AND r.deleted_at IS NULL",
    )
    .bind(request.recipe_id)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;
    let household_id: Option<Uuid> = row.try_get("household_id")?;
    let Some(household_id) = household_id else {
        return Err(AppError::Forbidden {
            code: HOUSEHOLD_REQUIRED,
            detail: "the recipe has no household and a Verified Cook needs one".to_owned(),
        });
    };
    let is_member: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM household_members WHERE household_id = $1 AND uid = $2)",
    )
    .bind(household_id)
    .bind(uid)
    .fetch_one(pool)
    .await?;
    if !is_member {
        return Err(AppError::NotFound);
    }
    let household_members: i64 = row.try_get("household_members")?;
    let evaluation: Option<serde_json::Value> = row.try_get("safety_evaluation")?;
    if !evaluation_covers_household(evaluation.as_ref(), household_members) {
        return Err(AppError::Forbidden {
            code: SAFETY_NOT_VERIFIED,
            detail: "the stored evaluation is missing, not every member is SAFE, or it \
                     does not cover every household member"
                .to_owned(),
        });
    }
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO verified_cooks \
         (id, recipe_id, uid, household_ref, all_members_safe, rating_centi, \
          completed, feedback_present, cook_session_id) \
         VALUES ($1, $2, $3, $4, true, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(request.recipe_id)
    .bind(uid)
    .bind(household_ref(household_id, uid))
    .bind(rating_centi)
    .bind(facts.completed)
    .bind(facts.feedback_present)
    .bind(request.cook_session_id)
    .execute(pool)
    .await;
    match inserted {
        Ok(done) if done.rows_affected() == 1 => {}
        Ok(_) => return Err(already_attested()),
        // The unique index on cook_session_id refuses a replay of a session.
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23505") => {
            return Err(already_attested());
        }
        Err(error) => return Err(error.into()),
    }
    Ok(VerifiedCookResponse {
        id,
        recipe_id: request.recipe_id,
        can_review: true,
    })
}

/// The facts a Verified Cook reads from the caller's persisted session.
struct SessionFacts {
    /// The server accepted the completion of the cook.
    completed: bool,
    /// The cook recorded feedback.
    feedback_present: bool,
}

/// Loads the facts of the session named by `request`, scoped to the caller
/// and the recipe.
///
/// Another account's session, or one of another recipe, is indistinguishable
/// from a missing one (`404`), so the answer never hints that it exists.
async fn session_facts(
    pool: &PgPool,
    uid: &str,
    request: &VerifiedCookRequest,
) -> Result<SessionFacts, AppError> {
    let row = sqlx::query(
        "SELECT completed_at IS NOT NULL AS completed, feedback_present \
         FROM cook_sessions WHERE id = $1 AND uid = $2 AND recipe_id = $3",
    )
    .bind(request.cook_session_id)
    .bind(uid)
    .bind(request.recipe_id)
    .fetch_optional(pool)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(SessionFacts {
        completed: row.try_get("completed")?,
        feedback_present: row.try_get("feedback_present")?,
    })
}

/// The typed refusal of a session attested twice.
fn already_attested() -> AppError {
    AppError::Conflict {
        code: COOK_ALREADY_ATTESTED,
        detail: "this cook session already produced a Verified Cook".to_owned(),
    }
}

/// Whether a stored evaluation is all-`SAFE` and covers every current
/// household member.
///
/// Anything else (absent, unreadable, `WARNING`, `UNKNOWN`, empty household,
/// a member count mismatch) is not verified: the golden rule never turns
/// missing proof into `SAFE`.
///
/// The member *identity* is not checkable here: a verdict carries an alias,
/// not the account id, so the count is the only comparable fact. A member
/// added or removed after the evaluation refuses the cook; a same-size swap
/// stays undetectable, as documented in the module header.
fn evaluation_covers_household(
    evaluation: Option<&serde_json::Value>,
    household_members: i64,
) -> bool {
    let Some(evaluation) = evaluation
        .cloned()
        .and_then(|value| serde_json::from_value::<sazn_proto::SafetyEvaluation>(value).ok())
    else {
        return false;
    };
    usize::try_from(household_members).is_ok_and(|members| {
        members > 0 && members == evaluation.by_member.len() && evaluation.all_members_safe()
    })
}

/// Pseudonymous household reference: SHA-256 of a domain tag, the household
/// UUID bytes and the caller's uid as per-user salt (SAFETY.md section 2:
/// `SHA-256(household_id || salt_por_usuario)`). Neither id appears in clear.
fn household_ref(household_id: Uuid, uid: &str) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(HOUSEHOLD_REF_DOMAIN);
    hasher.update(household_id.as_bytes());
    hasher.update(uid.as_bytes());
    hasher.finalize().to_vec()
}

#[cfg(test)]
mod tests {
    use sazn_core::num::ConfidenceBp;
    use sazn_proto::{MemberVerdict, RtsLabel, SafetyEvaluation, SafetyStatus, VerdictFreshness};
    use uuid::Uuid;

    use super::{evaluation_covers_household, household_ref};

    fn evaluation(statuses: &[SafetyStatus]) -> SafetyEvaluation {
        SafetyEvaluation {
            by_member: statuses
                .iter()
                .map(|status| MemberVerdict {
                    member_alias: "Ana".to_owned(),
                    status: *status,
                    confidence_bp: ConfidenceBp::CERTAIN,
                    reasons: Vec::new(),
                })
                .collect(),
            rts: RtsLabel::Verified,
            freshness: VerdictFreshness::Fresh,
            evaluated_at_epoch_s: 1_700_000_000,
            engine_version: "1.0.0".to_owned(),
        }
    }

    fn stored(evaluation: &SafetyEvaluation) -> Option<serde_json::Value> {
        serde_json::to_value(evaluation).ok()
    }

    #[test]
    fn only_an_all_safe_evaluation_covering_every_member_verifies_a_cook() {
        let safe = evaluation(&[SafetyStatus::Safe, SafetyStatus::Safe]);
        assert!(evaluation_covers_household(stored(&safe).as_ref(), 2));

        for status in [SafetyStatus::Warning, SafetyStatus::Unknown] {
            let mixed = evaluation(&[SafetyStatus::Safe, status]);
            assert!(
                !evaluation_covers_household(stored(&mixed).as_ref(), 2),
                "{status:?}"
            );
        }
        // A member the evaluation does not cover refuses the cook, whichever
        // side is larger: the count is the only comparable fact.
        assert!(!evaluation_covers_household(stored(&safe).as_ref(), 3));
        assert!(!evaluation_covers_household(stored(&safe).as_ref(), 1));
        // An empty household is not safe, and absent or unreadable data fails
        // closed too.
        assert!(!evaluation_covers_household(
            stored(&evaluation(&[])).as_ref(),
            0
        ));
        assert!(!evaluation_covers_household(None, 2));
        assert!(!evaluation_covers_household(
            Some(&serde_json::json!({"members": []})),
            2
        ));
        assert!(!evaluation_covers_household(
            Some(&serde_json::json!("safe")),
            2
        ));
    }

    #[test]
    fn the_household_reference_is_a_deterministic_salted_hash() {
        let household = Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0);
        let first = household_ref(household, "user-1");
        assert_eq!(first.len(), 32);
        assert_eq!(first, household_ref(household, "user-1"));
        // The clear ids never appear in the reference.
        for clear in [household.as_bytes().as_slice(), b"user-1"] {
            assert!(!first.windows(clear.len()).any(|window| window == clear));
        }
        // Different households and different users hash differently: the
        // uid is the per-user salt.
        assert_ne!(first, household_ref(Uuid::from_u128(0x0), "user-1"));
        assert_ne!(first, household_ref(household, "user-2"));
    }
}
