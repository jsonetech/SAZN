//! HTTP handlers. All routes are documented in `docs/DESIGN.md` (ANEXO-A).

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::header::{self, HeaderName};
use axum::http::HeaderValue;
use axum::response::{IntoResponse, Response};
use axum::Json;
use sazn_core::num::MicroUsd;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use tokio::sync::broadcast;
use url::Url;
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::credits::{self, LedgerQueryError};
use crate::error::AppError;
use crate::policy::{Capability, Plan, PlanLimits, PolicyDecision, Usage};
use crate::state::AppState;

/// Placeholder cost estimate for one recipe import, in micro-USD.
/// Real pricing lives in server configuration (BLUEPRINT §8.3).
const IMPORT_ESTIMATE_MICRO_USD: u64 = 2_000;

/// Entitlements returned to the client (shape of BLUEPRINT §8.1).
#[derive(Debug, Clone, Serialize)]
pub struct EntitlementsResponse {
    /// Plan name.
    pub plan: String,
    /// Integer limits for that plan.
    pub limits: PlanLimits,
}

/// Usage and credit summary for the authenticated user.
#[derive(Debug, Clone, Serialize)]
pub struct UsageResponse {
    /// Plan name.
    pub plan: String,
    /// Credits ready to spend.
    pub credits_available_micro_usd: u64,
    /// Credits reserved by in-flight calls.
    pub credits_held_micro_usd: u64,
    /// Integer limits for that plan.
    pub limits: PlanLimits,
}

/// Request body for safety evaluation.
#[derive(Debug, Clone, Deserialize)]
pub struct SafetyEvaluateRequest {
    /// Recipe to evaluate.
    pub recipe_id: Uuid,
}

/// Provisional response until the engine is wired through `sazn-proto` DTOs.
#[derive(Debug, Clone, Serialize)]
pub struct SafetyEvaluateResponse {
    /// Recipe that was addressed.
    pub recipe_id: Uuid,
    /// Policy outcome. `allowed` by RS-09: safety is never gated.
    pub policy: &'static str,
    /// Engine status.
    pub evaluation: &'static str,
}

/// Request body for URL import.
#[derive(Debug, Clone, Deserialize)]
pub struct ImportUrlRequest {
    /// Page to import.
    pub url: String,
}

/// Result of a guarded fetch. Parsing lands with R7.
#[derive(Debug, Clone, Serialize)]
pub struct ImportUrlResponse {
    /// Body bytes fetched (bounded by the SSRF policy).
    pub fetched_bytes: usize,
    /// Allowlisted content type.
    pub content_type: String,
}

/// Entitlements for the authenticated user.
///
/// # Errors
///
/// Returns `404` when the user does not exist and `503` when Postgres is
/// unreachable.
pub async fn entitlements(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
) -> Result<Json<EntitlementsResponse>, AppError> {
    let plan = load_plan(&state.db, &subject).await?;
    Ok(Json(EntitlementsResponse {
        plan: plan.as_str().to_owned(),
        limits: state.policy.limits(plan),
    }))
}

/// Usage and credit balance for the authenticated user.
///
/// # Errors
///
/// Returns `404` when the user does not exist, `503` when Postgres is
/// unreachable, and `500` when the ledger is inconsistent.
pub async fn usage(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
) -> Result<Json<UsageResponse>, AppError> {
    let plan = load_plan(&state.db, &subject).await?;
    let account = credits::load_account(&state.db, &subject)
        .await
        .map_err(ledger_error)?;
    Ok(Json(UsageResponse {
        plan: plan.as_str().to_owned(),
        credits_available_micro_usd: account.available().value(),
        credits_held_micro_usd: account.held().value(),
        limits: state.policy.limits(plan),
    }))
}

/// Evaluates a recipe's safety. Never gated (RS-09).
///
/// # Errors
///
/// Returns `400` for a malformed body and `404`/`503` when the user cannot be
/// loaded.
pub async fn safety_evaluate(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    payload: Result<Json<SafetyEvaluateRequest>, JsonRejection>,
) -> Result<Json<SafetyEvaluateResponse>, AppError> {
    let Json(request) = payload.map_err(|rejection| AppError::BadRequest {
        detail: rejection.body_text(),
    })?;
    let _plan = load_plan(&state.db, &subject).await?;
    match state.policy.check_safety_evaluate() {
        PolicyDecision::Allowed => {}
        PolicyDecision::Denied(reason) => {
            return Err(AppError::Forbidden {
                code: reason.code,
                detail: reason.detail,
            })
        }
    }
    // The R5 engine is wired in once the wire DTOs exist in `sazn-proto`.
    Ok(Json(SafetyEvaluateResponse {
        recipe_id: request.recipe_id,
        policy: "allowed",
        evaluation: "pending_engine_wiring",
    }))
}

/// Imports a recipe from a URL through the SSRF guard.
///
/// # Errors
///
/// Returns `400` for an invalid or blocked URL, `403` when the plan or the
/// credit balance denies the call, and `503` when Postgres is unreachable.
pub async fn import_url(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    payload: Result<Json<ImportUrlRequest>, JsonRejection>,
) -> Result<Json<ImportUrlResponse>, AppError> {
    let Json(request) = payload.map_err(|rejection| AppError::BadRequest {
        detail: rejection.body_text(),
    })?;
    let url = Url::parse(&request.url).map_err(|error| AppError::BadRequest {
        detail: format!("invalid url: {error}"),
    })?;
    // Cheap SSRF rejection before any database or network work.
    state.fetcher.policy().check_url(&url)?;
    let plan = load_plan(&state.db, &subject).await?;
    let account = credits::load_account(&state.db, &subject)
        .await
        .map_err(ledger_error)?;
    let decision = state.policy.check_ai_capability(
        plan,
        Capability::RecipeImport,
        Usage::default(),
        account.available().value(),
        MicroUsd::new(IMPORT_ESTIMATE_MICRO_USD),
    );
    if let PolicyDecision::Denied(reason) = decision {
        return Err(AppError::Forbidden {
            code: reason.code,
            detail: reason.detail,
        });
    }
    let document = state.fetcher.fetch(&url).await?;
    Ok(Json(ImportUrlResponse {
        fetched_bytes: document.body.len(),
        content_type: document.content_type,
    }))
}

/// SSE feed of shopping-list changes.
///
/// Each request returns one finite SSE batch and closes; `EventSource`
/// reconnects automatically, so no long-lived stream adapter is required.
///
/// # Errors
///
/// Returns `400` when `list_id` is not a UUID and `503` when the realtime
/// bridge is gone.
pub async fn shopping_events(
    State(state): State<Arc<AppState>>,
    _user: AuthUser,
    Path(list_id): Path<String>,
) -> Result<Response, AppError> {
    let list_uuid = Uuid::parse_str(&list_id).map_err(|_| AppError::BadRequest {
        detail: "list_id must be a UUID".to_owned(),
    })?;
    let channel = format!("shopping_{list_uuid}");
    let mut events = state.realtime.subscribe();
    state
        .realtime
        .listen(&channel)
        .await
        .map_err(|error| AppError::ServiceUnavailable {
            detail: error.to_string(),
        })?;
    let mut body = String::new();
    let deadline =
        tokio::time::Instant::now() + Duration::from_millis(state.config.sse_batch_window_ms);
    loop {
        match tokio::time::timeout_at(deadline, events.recv()).await {
            Ok(Ok(event)) => {
                if event.channel == channel {
                    body.push_str(&event.to_sse_frame());
                }
            }
            Ok(Err(broadcast::error::RecvError::Lagged(skipped))) => {
                write!(body, "event: lagged\ndata: {skipped}\n\n")
                    .map_err(|_| AppError::Internal)?;
                break;
            }
            Ok(Err(broadcast::error::RecvError::Closed)) => break,
            Err(_elapsed) => break,
        }
    }
    let headers = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/event-stream"),
        ),
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        (
            HeaderName::from_static("x-accel-buffering"),
            HeaderValue::from_static("no"),
        ),
    ];
    Ok((headers, body).into_response())
}

/// Loads the caller's plan, defaulting unknown values to `Free`.
async fn load_plan(pool: &PgPool, uid: &str) -> Result<Plan, AppError> {
    let row = sqlx::query("SELECT entitlement_plan FROM users WHERE uid = $1")
        .bind(uid)
        .fetch_optional(pool)
        .await?;
    match row {
        None => Err(AppError::NotFound),
        Some(row) => {
            let raw: String = row.try_get("entitlement_plan")?;
            Ok(Plan::parse(&raw).unwrap_or(Plan::Free))
        }
    }
}

/// Maps ledger failures: database errors keep their status, invariant
/// violations are internal errors logged with full detail.
fn ledger_error(error: LedgerQueryError) -> AppError {
    match error {
        LedgerQueryError::Database(error) => AppError::Database(error),
        other => {
            tracing::error!(error = %other, "credit ledger failure");
            AppError::Internal
        }
    }
}
