//! OIDC bearer-token authentication.
//!
//! The server verifies tokens; it never issues them. Without a configured
//! issuer the protected routes fail closed with `503` instead of running
//! unauthenticated.
//!
//! There is deliberately no `/login` or `/callback` route here: the OIDC
//! authorization redirect, the code exchange and session-cookie seeding are
//! deployment configuration (identity provider plus reverse proxy), and the
//! documentation defines no such endpoints for `sazn-server`.

pub mod jwks;
pub mod oidc;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;

use crate::error::AppError;
use crate::state::AppState;

/// Claims accepted from a verified bearer token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedClaims {
    /// Stable user identifier (`sub` claim).
    pub subject: String,
}

/// Boxed verification future keeping [`TokenVerifier`] object-safe.
pub type VerifyFuture<'a> =
    Pin<Box<dyn Future<Output = Result<VerifiedClaims, AuthError>> + Send + 'a>>;

/// Verifies bearer tokens. Implementations must be shareable across tasks.
pub trait TokenVerifier: Send + Sync {
    /// Verifies `token` and returns its claims.
    fn verify<'a>(&'a self, token: &'a str) -> VerifyFuture<'a>;
}

/// Authentication failures. Never carries the raw token.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    /// No OIDC issuer is configured for this deployment.
    #[error("authentication is not configured")]
    NotConfigured,
    /// The request had no `Authorization` header.
    #[error("missing bearer token")]
    MissingToken,
    /// The `Authorization` header is not a well-formed bearer credential.
    #[error("malformed authorization header")]
    MalformedHeader,
    /// The OIDC settings are unusable.
    #[error("invalid OIDC configuration: {0}")]
    InvalidConfiguration(String),
    /// Signature, issuer, audience or expiry check failed.
    #[error("token rejected: {0}")]
    InvalidToken(String),
    /// The verified token carries no `sub` claim.
    #[error("token has no subject claim")]
    MissingSubject,
    /// The key set could not be fetched.
    #[error("JWKS unavailable: {0}")]
    JwksUnavailable(String),
}

/// Authenticated user extracted from the `Authorization: Bearer` header.
///
/// The extractor fails closed: `401` for a bad or missing token and `503`
/// when the deployment has no OIDC configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthUser {
    /// OIDC subject (`sub`).
    pub subject: String,
}

impl FromRequestParts<Arc<AppState>> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let verifier = state.auth.as_ref().ok_or(AuthError::NotConfigured)?;
        let header = parts
            .headers
            .get(AUTHORIZATION)
            .ok_or(AuthError::MissingToken)?;
        let raw = header.to_str().map_err(|_| AuthError::MalformedHeader)?;
        let (scheme, token) = raw.split_once(' ').ok_or(AuthError::MalformedHeader)?;
        if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() {
            return Err(AuthError::MalformedHeader.into());
        }
        let claims = verifier.verify(token).await?;
        Ok(Self {
            subject: claims.subject,
        })
    }
}
