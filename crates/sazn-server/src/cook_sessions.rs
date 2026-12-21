//! Cook sessions: the server owns the fact that a cook happened.
//!
//! ADR-0017 recorded that `completed` and `feedback_present` were client
//! assertions because Cook Mode ran offline and nothing persisted the session
//! server-side. This module persists it (migration 0005), so
//! `POST /api/verified-cooks` can read both facts from the stored row.
//!
//! - Every route is OIDC-authenticated and owner-only: each statement binds
//!   the caller's `uid`, so another account's session is indistinguishable
//!   from a missing one (`404`).
//! - The progress payload is integer-only (RS-04): step cursor, checked
//!   checklist indexes and timers in whole seconds, stored as JSONB.
//! - Completion is a server judgement: `complete` sets `completed_at` only
//!   when the recipe declares steps and the recorded progress reached the
//!   last one. Anything unreadable refuses (fail closed).
//! - One open session per account and recipe: a second `start` resumes it.
//!   Finished sessions stay as history, so a recipe cooked twice has two.
//! - Feedback is recorded on the latest session of the recipe, finished or
//!   not: a cook may rate before or after pressing complete.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use sazn_core::num::CentiStars;
use sazn_proto::{
    CookSessionFeedbackRequest, CookSessionProgressRequest, CookSessionStartRequest,
    CookSessionTimer, CookSessionView,
};
use sqlx::{AssertSqlSafe, Row};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::AppError;
use crate::state::AppState;

/// Machine-readable code of a completion refused because the recorded
/// progress does not cover every step of the recipe.
pub const COOK_NOT_COMPLETE: &str = "COOK_NOT_COMPLETE";

/// Longest accepted checked-steps list.
pub const MAX_CHECKED_STEPS: usize = 1024;
/// Longest accepted timer list of one session.
pub const MAX_TIMERS: usize = 64;
/// Largest accepted step cursor or checklist index.
pub const MAX_STEP_INDEX: u32 = 100_000;
/// Longest accepted timer duration, in seconds (one week).
pub const MAX_TIMER_SECONDS: u32 = 7 * 24 * 60 * 60;

/// Columns every read of a session returns, so the view is built once.
const SESSION_COLUMNS: &str = "id::text AS id, recipe_id::text AS recipe_id, \
     step_index::bigint AS step_index, checked_steps, timers, \
     EXTRACT(EPOCH FROM completed_at)::bigint AS completed_at_epoch_s, feedback_present";

/// Parses the recipe reference: the canonical UUID text of `recipes.id`.
fn recipe_id_of(reference: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(reference.trim()).map_err(|_| AppError::BadRequest {
        detail: "recipe_id must be the UUID of a server recipe".to_owned(),
    })
}

/// Validates the progress payload before it is stored.
///
/// Bounds keep one session from becoming an unbounded document; every field is
/// an integer already (the DTO has no floats).
fn validate_progress(request: &CookSessionProgressRequest) -> Result<(), AppError> {
    let refuse = |detail: String| Err(AppError::BadRequest { detail });
    if request.step_index > MAX_STEP_INDEX {
        return refuse(format!("step_index must be at most {MAX_STEP_INDEX}"));
    }
    if request.checked_steps.len() > MAX_CHECKED_STEPS {
        return refuse(format!(
            "checked_steps accepts at most {MAX_CHECKED_STEPS} entries"
        ));
    }
    if request
        .checked_steps
        .iter()
        .any(|index| *index > MAX_STEP_INDEX)
    {
        return refuse(format!(
            "every checked step index must be at most {MAX_STEP_INDEX}"
        ));
    }
    if request.timers.len() > MAX_TIMERS {
        return refuse(format!("timers accepts at most {MAX_TIMERS} entries"));
    }
    if request.timers.iter().any(timer_out_of_range) {
        return refuse(format!(
            "timer fields out of range: step and duration at most \
             {MAX_STEP_INDEX}/{MAX_TIMER_SECONDS}, remaining within the duration, \
             non-negative end instant"
        ));
    }
    Ok(())
}

/// Whether one timer carries values outside the accepted ranges.
fn timer_out_of_range(timer: &CookSessionTimer) -> bool {
    timer.step_index > MAX_STEP_INDEX
        || timer.duration_s.value() > MAX_TIMER_SECONDS
        || timer.paused_remaining_s.value() > timer.duration_s.value()
        || timer.ends_at_epoch_s < 0
}

/// Whether the recorded progress satisfies the completion conditions.
///
/// The server can check exactly one progress fact from the stored data: the
/// recipe declares its steps in `recipes.content`, and the recorded furthest
/// step proves every step was visited (navigation is sequential and clamped).
/// A recipe without a readable step list never completes: absent proof is not
/// completion, the same way it is not `Safe`.
fn completion_ready(furthest_step: u32, declared_steps: usize) -> bool {
    declared_steps > 0
        && usize::try_from(furthest_step)
            .is_ok_and(|reached| reached.saturating_add(1) >= declared_steps)
}

/// Number of steps the stored recipe declares, `0` when unreadable.
fn declared_step_count(content: &serde_json::Value) -> usize {
    content
        .get("steps")
        .and_then(serde_json::Value::as_array)
        .map_or(0, Vec::len)
}

/// Builds the view of one stored session row.
fn view_of(row: &sqlx::postgres::PgRow) -> Result<CookSessionView, AppError> {
    let step_index: i64 = row.try_get("step_index")?;
    let checked: serde_json::Value = row.try_get("checked_steps")?;
    let timers: serde_json::Value = row.try_get("timers")?;
    Ok(CookSessionView {
        id: row.try_get("id")?,
        recipe_id: row.try_get("recipe_id")?,
        step_index: u32::try_from(step_index).map_err(|_| AppError::Internal)?,
        checked_steps: serde_json::from_value(checked).map_err(|_| AppError::Internal)?,
        timers: serde_json::from_value(timers).map_err(|_| AppError::Internal)?,
        completed_at_epoch_s: row.try_get("completed_at_epoch_s")?,
        feedback_present: row.try_get("feedback_present")?,
    })
}

/// Opens or resumes the cook of one recipe (`POST /api/cook-sessions`).
///
/// # Errors
///
/// Returns `400` for a malformed body or a non-UUID recipe reference, `401`
/// without a valid token, `404` when the caller has no such recipe, and `503`
/// when Postgres is unreachable.
pub async fn start(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    payload: Result<Json<CookSessionStartRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<CookSessionView>), AppError> {
    let Json(request) = payload.map_err(|rejection| AppError::BadRequest {
        detail: rejection.body_text(),
    })?;
    let recipe_id = recipe_id_of(&request.recipe_id)?;
    let row = sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO cook_sessions (id, uid, recipe_id) \
         SELECT $1, $2, r.id FROM recipes r WHERE r.id = $3 AND r.deleted_at IS NULL \
         ON CONFLICT (uid, recipe_id) WHERE completed_at IS NULL \
         DO UPDATE SET uid = cook_sessions.uid \
         RETURNING {SESSION_COLUMNS}"
    )))
    .bind(Uuid::new_v4())
    .bind(&subject)
    .bind(recipe_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok((StatusCode::OK, Json(view_of(&row)?)))
}

/// Replaces the progress of the open cook
/// (`PUT /api/cook-sessions/{recipe_id}/progress`).
///
/// The open session is created when the client sends progress before
/// starting; the furthest step only grows, so going back a step never erases
/// that a later one was visited.
///
/// # Errors
///
/// Returns `400` for a malformed body, a non-UUID reference or out-of-range
/// values, `401` without a valid token, `404` when the caller has no such
/// recipe, and `503` when Postgres is unreachable.
pub async fn update_progress(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    Path(recipe_ref): Path<String>,
    payload: Result<Json<CookSessionProgressRequest>, JsonRejection>,
) -> Result<Json<CookSessionView>, AppError> {
    let recipe_id = recipe_id_of(&recipe_ref)?;
    let Json(request) = payload.map_err(|rejection| AppError::BadRequest {
        detail: rejection.body_text(),
    })?;
    validate_progress(&request)?;
    let mut checked = request.checked_steps;
    checked.sort_unstable();
    checked.dedup();
    let checked = serde_json::to_value(&checked).map_err(|_| AppError::Internal)?;
    let timers = serde_json::to_value(&request.timers).map_err(|_| AppError::Internal)?;
    let row = sqlx::query(AssertSqlSafe(format!(
        "INSERT INTO cook_sessions \
         (id, uid, recipe_id, step_index, furthest_step, checked_steps, timers) \
         SELECT $1, $2, r.id, $4, $4, $5, $6 \
         FROM recipes r WHERE r.id = $3 AND r.deleted_at IS NULL \
         ON CONFLICT (uid, recipe_id) WHERE completed_at IS NULL \
         DO UPDATE SET step_index = EXCLUDED.step_index, \
                       furthest_step = GREATEST(cook_sessions.furthest_step, EXCLUDED.furthest_step), \
                       checked_steps = EXCLUDED.checked_steps, \
                       timers = EXCLUDED.timers, \
                       updated_at = now() \
         RETURNING {SESSION_COLUMNS}"
    )))
    .bind(Uuid::new_v4())
    .bind(&subject)
    .bind(recipe_id)
    .bind(i64::from(request.step_index))
    .bind(checked)
    .bind(timers)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(Json(view_of(&row)?))
}

/// Records the feedback of the latest cook of a recipe
/// (`POST /api/cook-sessions/{recipe_id}/feedback`).
///
/// # Errors
///
/// Returns `400` for a malformed body, a non-UUID reference or a rating out of
/// range, `401` without a valid token, `404` when the caller has no session of
/// that recipe, and `503` when Postgres is unreachable.
pub async fn submit_feedback(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    Path(recipe_ref): Path<String>,
    payload: Result<Json<CookSessionFeedbackRequest>, JsonRejection>,
) -> Result<Json<CookSessionView>, AppError> {
    let recipe_id = recipe_id_of(&recipe_ref)?;
    let Json(request) = payload.map_err(|rejection| AppError::BadRequest {
        detail: rejection.body_text(),
    })?;
    let rating = CentiStars::new(request.rating_centi).map_err(|_| AppError::BadRequest {
        detail: format!(
            "rating_centi must be an integer between 0 and {}",
            CentiStars::MAX
        ),
    })?;
    let rating_centi = i16::try_from(rating.value()).map_err(|_| AppError::BadRequest {
        detail: "rating_centi does not fit the stored column".to_owned(),
    })?;
    let row = sqlx::query(AssertSqlSafe(format!(
        "UPDATE cook_sessions \
         SET feedback_present = true, feedback_rating_centi = $3, updated_at = now() \
         WHERE id = (SELECT id FROM cook_sessions \
                     WHERE uid = $1 AND recipe_id = $2 \
                     ORDER BY started_at DESC, id DESC LIMIT 1) \
         RETURNING {SESSION_COLUMNS}"
    )))
    .bind(&subject)
    .bind(recipe_id)
    .bind(rating_centi)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(Json(view_of(&row)?))
}

/// Completes the open cook of a recipe
/// (`POST /api/cook-sessions/{recipe_id}/complete`).
///
/// `completed_at` is set here and only here, and only when
/// [`completion_ready`] accepts the recorded progress. Repeating the call
/// answers the already completed session instead of failing.
///
/// # Errors
///
/// Returns `400` for a non-UUID reference, `401` without a valid token, `404`
/// when the caller has no such session or recipe, `409` with [`COOK_NOT_COMPLETE`]
/// when the progress does not cover every step, and `503` when Postgres is
/// unreachable.
pub async fn complete(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    Path(recipe_ref): Path<String>,
) -> Result<Json<CookSessionView>, AppError> {
    let recipe_id = recipe_id_of(&recipe_ref)?;
    let open = sqlx::query(
        "SELECT id, furthest_step::bigint AS furthest_step FROM cook_sessions \
         WHERE uid = $1 AND recipe_id = $2 AND completed_at IS NULL \
         ORDER BY started_at DESC, id DESC LIMIT 1",
    )
    .bind(&subject)
    .bind(recipe_id)
    .fetch_optional(&state.db)
    .await?;
    let Some(open) = open else {
        // No cook in progress: answer the last completed one, if any, so a
        // retried request is idempotent.
        let row = sqlx::query(AssertSqlSafe(format!(
            "SELECT {SESSION_COLUMNS} FROM cook_sessions \
             WHERE uid = $1 AND recipe_id = $2 AND completed_at IS NOT NULL \
             ORDER BY started_at DESC, id DESC LIMIT 1"
        )))
        .bind(&subject)
        .bind(recipe_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound)?;
        return Ok(Json(view_of(&row)?));
    };
    let session_id: Uuid = open.try_get("id")?;
    let furthest: i64 = open.try_get("furthest_step")?;
    let furthest = u32::try_from(furthest).map_err(|_| AppError::Internal)?;
    let content: serde_json::Value =
        sqlx::query_scalar("SELECT content FROM recipes WHERE id = $1 AND deleted_at IS NULL")
            .bind(recipe_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(AppError::NotFound)?;
    if !completion_ready(furthest, declared_step_count(&content)) {
        return Err(AppError::Conflict {
            code: COOK_NOT_COMPLETE,
            detail: "every step of the recipe must be visited before completing the cook"
                .to_owned(),
        });
    }
    let row = sqlx::query(AssertSqlSafe(format!(
        "UPDATE cook_sessions SET completed_at = now(), updated_at = now() \
         WHERE id = $1 AND uid = $2 \
         RETURNING {SESSION_COLUMNS}"
    )))
    .bind(session_id)
    .bind(&subject)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(view_of(&row)?))
}

#[cfg(test)]
mod tests {
    use sazn_core::num::Seconds;
    use sazn_proto::{CookSessionProgressRequest, CookSessionTimer, TimerPhase};

    use super::{
        completion_ready, declared_step_count, recipe_id_of, timer_out_of_range, validate_progress,
        MAX_TIMERS, MAX_TIMER_SECONDS,
    };

    fn timer() -> CookSessionTimer {
        CookSessionTimer {
            id: 0,
            step_index: 0,
            duration_s: Seconds::new(300),
            paused_remaining_s: Seconds::new(300),
            ends_at_epoch_s: 0,
            state: TimerPhase::Paused,
        }
    }

    #[test]
    fn completion_needs_a_declared_step_list() {
        // No steps known: nothing proves the cook finished.
        assert!(!completion_ready(0, 0));
        assert!(!completion_ready(9, 0));
    }

    #[test]
    fn completion_needs_every_step_visited() {
        assert!(completion_ready(0, 1));
        assert!(!completion_ready(0, 3));
        assert!(!completion_ready(1, 3));
        assert!(completion_ready(2, 3));
        // Going past the end (a recipe edited shorter) still completes.
        assert!(completion_ready(99, 3));
    }

    #[test]
    fn the_step_count_comes_from_the_stored_recipe() {
        assert_eq!(declared_step_count(&serde_json::json!({"steps": []})), 0);
        assert_eq!(
            declared_step_count(&serde_json::json!({"steps": [{"text": "a"}, {"text": "b"}]})),
            2
        );
        // Unreadable content declares nothing: completion refuses.
        assert_eq!(declared_step_count(&serde_json::json!({})), 0);
        assert_eq!(declared_step_count(&serde_json::json!({"steps": "two"})), 0);
    }

    #[test]
    fn only_a_server_recipe_uuid_names_a_recipe() {
        assert!(recipe_id_of("8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60").is_ok());
        for rejected in ["42", "", "not-a-uuid"] {
            assert!(recipe_id_of(rejected).is_err(), "{rejected}");
        }
    }

    #[test]
    fn progress_within_the_caps_is_accepted() {
        let request = CookSessionProgressRequest {
            step_index: 3,
            checked_steps: vec![0, 2],
            timers: vec![timer()],
        };
        assert!(validate_progress(&request).is_ok());
    }

    #[test]
    fn progress_beyond_the_caps_is_refused() {
        let too_many_timers = CookSessionProgressRequest {
            step_index: 0,
            checked_steps: Vec::new(),
            timers: vec![timer(); MAX_TIMERS + 1],
        };
        assert!(validate_progress(&too_many_timers).is_err());

        let long_timer = CookSessionProgressRequest {
            step_index: 0,
            checked_steps: Vec::new(),
            timers: vec![CookSessionTimer {
                duration_s: Seconds::new(MAX_TIMER_SECONDS.saturating_add(1)),
                ..timer()
            }],
        };
        assert!(validate_progress(&long_timer).is_err());
    }

    #[test]
    fn timer_ranges_are_checked_field_by_field() {
        assert!(!timer_out_of_range(&timer()));
        let remaining_beyond_duration = CookSessionTimer {
            paused_remaining_s: Seconds::new(301),
            ..timer()
        };
        assert!(timer_out_of_range(&remaining_beyond_duration));
        let negative_end = CookSessionTimer {
            ends_at_epoch_s: -1,
            ..timer()
        };
        assert!(timer_out_of_range(&negative_end));
    }
}
