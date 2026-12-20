//! HTTP handlers. All routes are documented in `docs/DESIGN.md` (ANEXO-A).

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::header::{self, HeaderName};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use sazn_core::num::MicroUsd;
use sazn_proto::{LiveVoiceToken, TtsRequest, TtsSpeech, VoiceSessionRequest};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use tokio::sync::broadcast;
use url::Url;
use uuid::Uuid;

use crate::account::{self, DataExport, DeleteOutcome};
use crate::auth::AuthUser;
use crate::credits::{self, LedgerQueryError};
use crate::error::AppError;
use crate::import::{self, ImportError, ImportedRecipe};
use crate::policy::{Capability, Plan, PlanLimits, PolicyDecision, Usage};
use crate::ssrf::MAX_BODY_BYTES;
use crate::state::AppState;
use crate::tts::provider::{TtsError, TtsLocale, MAX_SPEECH_BYTES};
use crate::voice::provider::{VoiceError, VoiceLocale};

/// Placeholder cost estimate for one recipe import, in micro-USD.
/// Real pricing lives in server configuration (BLUEPRINT §8.3).
const IMPORT_ESTIMATE_MICRO_USD: u64 = 2_000;

/// Placeholder cost estimate for one voice session, in micro-USD.
/// Real pricing lives in server configuration (BLUEPRINT §8.3).
const VOICE_ESTIMATE_MICRO_USD: u64 = 1_000;

/// Placeholder cost estimate for one synthesized step, in micro-USD.
/// Real pricing lives in server configuration (BLUEPRINT §8.3).
const TTS_ESTIMATE_MICRO_USD: u64 = 500;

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

/// Result of a URL import.
#[derive(Debug, Clone, Serialize)]
pub struct ImportUrlResponse {
    /// Final URL after redirects.
    pub url: String,
    /// Parsed recipe.
    pub recipe: ImportedRecipe,
}

/// Request body for text import.
#[derive(Debug, Clone, Deserialize)]
pub struct ImportTextRequest {
    /// HTML or JSON-LD payload.
    pub text: String,
    /// MIME type of `text`; defaults to `text/html`.
    pub content_type: Option<String>,
}

/// Result of a text import.
#[derive(Debug, Clone, Serialize)]
pub struct ImportTextResponse {
    /// Parsed recipe.
    pub recipe: ImportedRecipe,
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

/// Exports every personal record of the authenticated account as JSON.
///
/// The account is always the token subject: no request parameter can address
/// another user's data.
///
/// # Errors
///
/// Returns `404` when the account does not exist and `503` when Postgres is
/// unreachable.
pub async fn account_export(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
) -> Result<Json<DataExport>, AppError> {
    Ok(Json(account::export(&state.db, &subject).await?))
}

/// Deletes the authenticated account and its personal data. Idempotent.
///
/// # Errors
///
/// Returns `503` when Postgres is unreachable.
pub async fn account_delete(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
) -> Result<Json<DeleteOutcome>, AppError> {
    Ok(Json(account::delete(&state.db, &subject).await?))
}

/// Imports a recipe from a URL through the SSRF guard and `robots.txt`.
///
/// # Errors
///
/// Returns `400` for an invalid or blocked URL, `403` when the plan denies the
/// call or `robots.txt` disallows the page, `422` when the page has no
/// structured recipe, and `503` when Postgres is unreachable.
pub async fn import_url(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    payload: Result<Json<ImportUrlRequest>, JsonRejection>,
) -> Result<Json<ImportUrlResponse>, AppError> {
    let Json(request) = payload.map_err(|rejection| json_rejection(&rejection))?;
    let url = Url::parse(&request.url).map_err(|error| AppError::BadRequest {
        detail: format!("invalid url: {error}"),
    })?;
    // Cheap SSRF rejection before any database or network work.
    state.fetcher.policy().check_url(&url)?;
    check_import_allowed(&state, &subject).await?;
    import::ensure_robots_allowed(state.fetcher.as_ref(), &url).await?;
    let document = state.fetcher.fetch(&url).await?;
    if document.url != url {
        // A redirect must not bypass robots.txt for the page actually read.
        import::ensure_robots_allowed(state.fetcher.as_ref(), &document.url).await?;
    }
    let recipe = match import::parse_recipe(&document.body, &document.content_type) {
        Ok(recipe) => recipe,
        // AI is a fallback for documents without structured data, and only
        // when a provider is configured.
        Err(ImportError::NoStructuredData)
            if state.ai.is_some() && is_ai_importable(&document.content_type) =>
        {
            let body = String::from_utf8_lossy(&document.body);
            import_with_ai(&state, &subject, &body, &document.content_type).await?
        }
        Err(error) => return Err(error.into()),
    };
    Ok(Json(ImportUrlResponse {
        url: document.url.to_string(),
        recipe,
    }))
}

/// Imports a recipe from pasted HTML or JSON-LD.
///
/// The text is bounded by the same 2 MiB the fetcher enforces and by the
/// parser's MIME allowlist; this route never touches the network.
///
/// # Errors
///
/// Returns `413` when the text exceeds the bound, `415` for a MIME type the
/// importer cannot read, `422` when no structured recipe is present, `403`
/// when the plan denies the call and `503` when Postgres is unreachable.
pub async fn import_text(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    payload: Result<Json<ImportTextRequest>, JsonRejection>,
) -> Result<Json<ImportTextResponse>, AppError> {
    let Json(request) = payload.map_err(|rejection| json_rejection(&rejection))?;
    let content_type = request
        .content_type
        .unwrap_or_else(|| "text/html".to_owned());
    import::check_content_type(&content_type)?;
    if request.text.len() > MAX_BODY_BYTES {
        return Err(AppError::PayloadTooLarge {
            limit_bytes: MAX_BODY_BYTES,
        });
    }
    check_import_allowed(&state, &subject).await?;
    let recipe = match import::parse_recipe(request.text.as_bytes(), &content_type) {
        Ok(recipe) => recipe,
        Err(ImportError::NoStructuredData)
            if state.ai.is_some() && is_ai_importable(&content_type) =>
        {
            import_with_ai(&state, &subject, &request.text, &content_type).await?
        }
        Err(error) => return Err(error.into()),
    };
    Ok(Json(ImportTextResponse { recipe }))
}

/// Whether the AI parser can read this MIME type. The deterministic importer's
/// allowlist is the outer bound; the AI splits markup from plain text.
fn is_ai_importable(content_type: &str) -> bool {
    let mime = content_type
        .split(';')
        .next()
        .map_or("", str::trim)
        .to_ascii_lowercase();
    matches!(
        mime.as_str(),
        "text/html"
            | "application/xhtml+xml"
            | "text/plain"
            | "application/json"
            | "application/ld+json"
    )
}

/// Runs an AI capability for a document without structured data.
///
/// The provider is only reached when one is configured: without AI the caller
/// keeps the deterministic `422`.
async fn import_with_ai(
    state: &AppState,
    subject: &str,
    text: &str,
    content_type: &str,
) -> Result<ImportedRecipe, AppError> {
    let Some(ai) = state.ai.as_ref() else {
        return Err(ImportError::NoStructuredData.into());
    };
    let plain = content_type.starts_with("text/plain")
        || content_type.starts_with("application/json")
        || content_type.starts_with("application/ld+json");
    let outcome = if plain {
        ai.parse_recipe_from_text(text).await?
    } else {
        ai.parse_recipe_from_html(text).await?
    };
    // Every AI spend is observable and attributable (SECURITY.md).
    tracing::info!(
        uid = subject,
        cost_micro_usd = outcome.cost_micro_usd.value(),
        attempts = outcome.attempts,
        "AI recipe import completed"
    );
    Ok(outcome.recipe.into_imported())
}

/// Maps a JSON extraction failure, keeping the payload-limit status.
fn json_rejection(rejection: &JsonRejection) -> AppError {
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        AppError::PayloadTooLarge {
            limit_bytes: MAX_BODY_BYTES,
        }
    } else {
        AppError::BadRequest {
            detail: rejection.body_text(),
        }
    }
}

/// Enforces the plan's import allowance and the credit balance.
async fn check_import_allowed(state: &AppState, subject: &str) -> Result<(), AppError> {
    let plan = load_plan(&state.db, subject).await?;
    let account = credits::load_account(&state.db, subject)
        .await
        .map_err(ledger_error)?;
    let decision = state.policy.check_ai_capability(
        plan,
        Capability::RecipeImport,
        Usage::default(),
        account.available().value(),
        MicroUsd::new(IMPORT_ESTIMATE_MICRO_USD),
    );
    match decision {
        PolicyDecision::Allowed => Ok(()),
        PolicyDecision::Denied(reason) => Err(AppError::Forbidden {
            code: reason.code,
            detail: reason.detail,
        }),
    }
}

/// Mints an ephemeral Live API credential for Cook Mode voice.
///
/// The provider key never leaves this process: the client receives a
/// short-lived, model-scoped token for the conversational half, while local
/// grammar commands need no token at all (DESIGN A.5.2).
///
/// # Errors
///
/// Returns `400` for an unsupported locale, `403` when the plan has no voice
/// allowance or the credit balance cannot cover a session, `413` for an
/// oversized locale, `502` for a malformed provider answer, `503` when voice or
/// Postgres is unavailable, and `504` when the provider times out.
pub async fn voice_live_token(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    payload: Result<Json<VoiceSessionRequest>, JsonRejection>,
) -> Result<Json<LiveVoiceToken>, AppError> {
    let Json(request) = payload.map_err(|rejection| json_rejection(&rejection))?;
    let locale = VoiceLocale::parse(&request.locale)?;
    let Some(voice) = state.voice.as_ref() else {
        return Err(VoiceError::NotConfigured.into());
    };
    check_spoken_allowed(&state, &subject, VOICE_ESTIMATE_MICRO_USD).await?;
    let token = voice.mint(locale).await?;
    // Every voice session is observable and attributable (SECURITY.md). The
    // token itself is never logged.
    tracing::info!(
        uid = subject,
        model = %token.model,
        expires_at_epoch_s = token.expires_at_epoch_s,
        "voice live token minted"
    );
    Ok(Json(LiveVoiceToken {
        token: token.token,
        expires_at_epoch_s: token.expires_at_epoch_s,
        model: token.model,
    }))
}

/// Enforces the plan's voice allowance and the credit balance for a spoken
/// capability. Voice and speech synthesis draw from the same voice minutes:
/// the limits mirror BLUEPRINT §8.1, which has no separate TTS bucket.
async fn check_spoken_allowed(
    state: &AppState,
    subject: &str,
    estimate_micro_usd: u64,
) -> Result<(), AppError> {
    let plan = load_plan(&state.db, subject).await?;
    let account = credits::load_account(&state.db, subject)
        .await
        .map_err(ledger_error)?;
    let decision = state.policy.check_ai_capability(
        plan,
        Capability::Voice,
        Usage::default(),
        account.available().value(),
        MicroUsd::new(estimate_micro_usd),
    );
    match decision {
        PolicyDecision::Allowed => Ok(()),
        PolicyDecision::Denied(reason) => Err(AppError::Forbidden {
            code: reason.code,
            detail: reason.detail,
        }),
    }
}

/// Synthesizes speech for one Cook Mode step.
///
/// The text is spoken by the configured speech gateway; the provider key
/// never leaves this process. Neither the text nor the audio is logged.
///
/// # Errors
///
/// Returns `400` for an empty text or an unsupported locale, `403` when the
/// plan has no voice allowance or the credit balance cannot cover a
/// synthesis, `413` for text over the cap, `502` for a malformed provider
/// answer, `503` when TTS or Postgres is unavailable, and `504` when the
/// provider times out.
pub async fn tts_speech(
    State(state): State<Arc<AppState>>,
    AuthUser { subject }: AuthUser,
    payload: Result<Json<TtsRequest>, JsonRejection>,
) -> Result<Json<TtsSpeech>, AppError> {
    let Json(request) = payload.map_err(|rejection| json_rejection(&rejection))?;
    let locale = TtsLocale::parse(&request.locale)?;
    let text = request.text.trim();
    if text.is_empty() {
        return Err(TtsError::EmptyText.into());
    }
    if text.len() > MAX_SPEECH_BYTES {
        return Err(TtsError::InputTooLarge {
            limit_bytes: MAX_SPEECH_BYTES,
        }
        .into());
    }
    let Some(tts) = state.tts.as_ref() else {
        return Err(TtsError::NotConfigured.into());
    };
    check_spoken_allowed(&state, &subject, TTS_ESTIMATE_MICRO_USD).await?;
    let audio = tts.synthesize(text, locale).await?;
    // Every synthesis is observable and attributable without content: the
    // spoken text and the audio are never logged (SECURITY.md).
    tracing::info!(
        uid = subject,
        chars = text.chars().count(),
        mime_type = %audio.mime_type,
        duration_s = audio.duration_s.value(),
        "tts speech synthesized"
    );
    Ok(Json(TtsSpeech {
        audio_base64: audio.audio_base64,
        mime_type: audio.mime_type,
        duration_s: audio.duration_s,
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
