//! Liveness and readiness probes.
//!
//! Liveness never touches Postgres: a database outage must not restart a
//! healthy process. Readiness is the one that checks the pool.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::db;
use crate::error::AppError;
use crate::state::AppState;

/// Health payload.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HealthResponse {
    /// `ok` for liveness, `ready` for readiness.
    pub status: &'static str,
}

/// Liveness: the process answers HTTP.
pub async fn liveness() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

/// Readiness: Postgres answers `SELECT 1` within the configured timeout.
///
/// # Errors
///
/// Returns `503 SERVICE_UNAVAILABLE` when the database is unreachable.
pub async fn readiness(
    State(state): State<Arc<AppState>>,
) -> Result<Json<HealthResponse>, AppError> {
    let timeout = Duration::from_millis(state.config.db_acquire_timeout_ms);
    db::ping(&state.db, timeout)
        .await
        .map_err(|_| AppError::ServiceUnavailable {
            detail: "database unreachable".to_owned(),
        })?;
    Ok(Json(HealthResponse { status: "ready" }))
}
