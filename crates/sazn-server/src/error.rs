//! RFC 9457 `Problem Details` errors shared by every handler.
//!
//! Machine-readable `code` values are part of the API contract; humans read
//! `title` and `detail`. Internal diagnostics are logged, never serialized.

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use sazn_nexus::NexusError;
use serde::Serialize;

use crate::ai::capability::AiError;
use crate::auth::AuthError;
use crate::billing::provider::BillingError;
use crate::import::ImportError;
use crate::ssrf::SsrfError;
use crate::tts::provider::TtsError;
use crate::voice::provider::VoiceError;

/// The problem document returned for every error response.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Problem {
    /// URI identifying the problem type. `about:blank` means "use `code`".
    #[serde(rename = "type")]
    pub type_uri: String,
    /// Short human-readable summary.
    pub title: String,
    /// HTTP status code.
    pub status: u16,
    /// Stable machine-readable code.
    pub code: String,
    /// Human-readable explanation, when it is safe to disclose.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Every failure a handler can return.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// The request is syntactically valid but semantically wrong.
    #[error("bad request: {detail}")]
    BadRequest {
        /// Safe explanation.
        detail: String,
    },
    /// The caller is not authenticated.
    #[error("unauthorized: {detail}")]
    Unauthorized {
        /// Safe explanation.
        detail: String,
    },
    /// The caller is authenticated but not allowed.
    #[error("forbidden: {detail}")]
    Forbidden {
        /// Stable machine-readable code (e.g. `ENTITLEMENT_REQUIRED`).
        code: &'static str,
        /// Safe explanation.
        detail: String,
    },
    /// The request is valid but conflicts with the current state.
    #[error("conflict: {detail}")]
    Conflict {
        /// Stable machine-readable code (e.g. `COOK_NOT_COMPLETE`).
        code: &'static str,
        /// Safe explanation.
        detail: String,
    },
    /// The addressed resource exists but its stored data cannot be processed.
    #[error("unprocessable: {detail}")]
    UnprocessableEntity {
        /// Stable machine-readable code (e.g. `EVALUATION_INPUT_UNREADABLE`).
        code: &'static str,
        /// Safe explanation.
        detail: String,
    },
    /// The addressed resource does not exist.
    #[error("not found")]
    NotFound,
    /// The body exceeds the configured limit.
    #[error("payload too large (limit {limit_bytes} bytes)")]
    PayloadTooLarge {
        /// Configured limit.
        limit_bytes: usize,
    },
    /// The request body is in a format the endpoint cannot read.
    #[error("unsupported media type: {detail}")]
    UnsupportedMediaType {
        /// Safe explanation naming the accepted formats.
        detail: String,
    },
    /// The client exceeded its request rate.
    #[error("rate limited, retry after {retry_after_secs}s")]
    RateLimited {
        /// Whole seconds until the next token.
        retry_after_secs: u64,
    },
    /// No OIDC configuration exists for this deployment.
    #[error("authentication unavailable")]
    AuthUnavailable,
    /// An outbound fetch was blocked by the SSRF policy.
    #[error("blocked outbound request: {0}")]
    SsrfBlocked(#[from] SsrfError),
    /// The document could not be imported into a recipe.
    #[error("import failed: {0}")]
    Import(#[from] ImportError),
    /// An AI capability failed.
    #[error("AI call failed: {0}")]
    Ai(#[from] AiError),
    /// The voice token path failed.
    #[error("voice call failed: {0}")]
    Voice(#[from] VoiceError),
    /// The speech synthesis path failed.
    #[error("speech synthesis failed: {0}")]
    Tts(#[from] TtsError),
    /// The billing path failed.
    #[error("billing failed: {0}")]
    Billing(#[from] BillingError),
    /// Sealing through the `NexusZT` receipt sidecar failed.
    #[error("receipt sealing failed: {0}")]
    Nexus(#[from] NexusError),
    /// Token verification failed.
    #[error("authentication failed: {0}")]
    Auth(#[from] AuthError),
    /// Postgres failed or is unreachable.
    #[error("database unavailable")]
    Database(#[from] sqlx::Error),
    /// A dependency is temporarily unavailable.
    #[error("service unavailable: {detail}")]
    ServiceUnavailable {
        /// Safe explanation.
        detail: String,
    },
    /// Anything else. Details go to the log only.
    #[error("internal error")]
    Internal,
}

impl AppError {
    /// HTTP status for this error.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        match self {
            Self::BadRequest { .. } | Self::SsrfBlocked(_) => StatusCode::BAD_REQUEST,
            Self::Unauthorized { .. } => StatusCode::UNAUTHORIZED,
            Self::Forbidden { .. } => StatusCode::FORBIDDEN,
            Self::Conflict { .. } => StatusCode::CONFLICT,
            Self::UnprocessableEntity { .. } => StatusCode::UNPROCESSABLE_ENTITY,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::PayloadTooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
            Self::UnsupportedMediaType { .. } => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::Import(error) => match error {
                ImportError::NoStructuredData | ImportError::UndecodableBody { .. } => {
                    StatusCode::UNPROCESSABLE_ENTITY
                }
                ImportError::UnsupportedContentType(_) => StatusCode::UNSUPPORTED_MEDIA_TYPE,
                ImportError::TooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
                ImportError::RobotsDenied { .. } => StatusCode::FORBIDDEN,
            },
            Self::Ai(error) => match error {
                AiError::InputTooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
                AiError::Timeout => StatusCode::GATEWAY_TIMEOUT,
                AiError::SchemaInvalid { .. } => StatusCode::BAD_GATEWAY,
                AiError::BudgetExceeded { .. } => StatusCode::PAYMENT_REQUIRED,
                AiError::NotConfigured | AiError::Provider(_) | AiError::UnknownCapability => {
                    StatusCode::SERVICE_UNAVAILABLE
                }
            },
            Self::Voice(error) => match error {
                VoiceError::InputTooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
                VoiceError::LocaleNotSupported => StatusCode::BAD_REQUEST,
                VoiceError::Timeout => StatusCode::GATEWAY_TIMEOUT,
                VoiceError::InvalidResponse => StatusCode::BAD_GATEWAY,
                VoiceError::RateLimited
                | VoiceError::Unavailable
                | VoiceError::Rejected
                | VoiceError::NotConfigured => StatusCode::SERVICE_UNAVAILABLE,
            },
            Self::Tts(error) => match error {
                TtsError::EmptyText | TtsError::LocaleNotSupported => StatusCode::BAD_REQUEST,
                TtsError::InputTooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
                TtsError::Timeout => StatusCode::GATEWAY_TIMEOUT,
                TtsError::InvalidResponse => StatusCode::BAD_GATEWAY,
                TtsError::RateLimited
                | TtsError::Unavailable
                | TtsError::Rejected
                | TtsError::NotConfigured => StatusCode::SERVICE_UNAVAILABLE,
            },
            Self::Billing(error) => match error {
                BillingError::MalformedSignature
                | BillingError::InvalidSignature
                | BillingError::ExpiredTimestamp
                | BillingError::MalformedEvent => StatusCode::BAD_REQUEST,
                BillingError::Timeout => StatusCode::GATEWAY_TIMEOUT,
                BillingError::InvalidResponse => StatusCode::BAD_GATEWAY,
                BillingError::NoCustomer => StatusCode::NOT_FOUND,
                BillingError::NotConfigured
                | BillingError::PriceNotConfigured
                | BillingError::RateLimited
                | BillingError::Unavailable
                | BillingError::Rejected => StatusCode::SERVICE_UNAVAILABLE,
            },
            Self::Nexus(error) => match error {
                NexusError::Timeout => StatusCode::GATEWAY_TIMEOUT,
                NexusError::Rejected { .. }
                | NexusError::UnexpectedStatus { .. }
                | NexusError::MalformedResponse(_)
                | NexusError::Serialization(_) => StatusCode::BAD_GATEWAY,
                NexusError::Transport(_) | NexusError::Upstream { .. } => {
                    StatusCode::SERVICE_UNAVAILABLE
                }
            },
            Self::AuthUnavailable | Self::ServiceUnavailable { .. } | Self::Database(_) => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            Self::Auth(error) => match error {
                AuthError::NotConfigured => StatusCode::SERVICE_UNAVAILABLE,
                _ => StatusCode::UNAUTHORIZED,
            },
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// Stable machine-readable code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadRequest { .. } => "BAD_REQUEST",
            Self::Forbidden { code, .. }
            | Self::Conflict { code, .. }
            | Self::UnprocessableEntity { code, .. } => code,
            Self::NotFound => "NOT_FOUND",
            Self::PayloadTooLarge { .. } => "PAYLOAD_TOO_LARGE",
            Self::UnsupportedMediaType { .. } => "UNSUPPORTED_MEDIA_TYPE",
            Self::RateLimited { .. } => "RATE_LIMITED",
            Self::AuthUnavailable | Self::Auth(AuthError::NotConfigured) => "AUTH_UNAVAILABLE",
            Self::Unauthorized { .. } | Self::Auth(_) => "UNAUTHORIZED",
            Self::SsrfBlocked(_) => "SSRF_BLOCKED",
            Self::Import(error) => error.code(),
            Self::Ai(error) => error.code(),
            Self::Voice(error) => error.code(),
            Self::Tts(error) => error.code(),
            Self::Billing(error) => error.code(),
            Self::Nexus(_) => "RECEIPT_NOT_SEALED",
            Self::Database(_) => "DATABASE_UNAVAILABLE",
            Self::ServiceUnavailable { .. } => "SERVICE_UNAVAILABLE",
            Self::Internal => "INTERNAL",
        }
    }

    /// Short human-readable title.
    #[must_use]
    pub fn title(&self) -> &'static str {
        match self.status() {
            StatusCode::BAD_REQUEST => "Bad Request",
            StatusCode::UNAUTHORIZED => "Unauthorized",
            StatusCode::FORBIDDEN => "Forbidden",
            StatusCode::CONFLICT => "Conflict",
            StatusCode::NOT_FOUND => "Not Found",
            StatusCode::PAYLOAD_TOO_LARGE => "Payload Too Large",
            StatusCode::UNPROCESSABLE_ENTITY => "Unprocessable Entity",
            StatusCode::UNSUPPORTED_MEDIA_TYPE => "Unsupported Media Type",
            StatusCode::TOO_MANY_REQUESTS => "Too Many Requests",
            StatusCode::PAYMENT_REQUIRED => "Payment Required",
            StatusCode::BAD_GATEWAY => "Bad Gateway",
            StatusCode::GATEWAY_TIMEOUT => "Gateway Timeout",
            StatusCode::SERVICE_UNAVAILABLE => "Service Unavailable",
            _ => "Internal Server Error",
        }
    }

    /// Detail safe to disclose to the caller.
    #[must_use]
    pub fn detail(&self) -> Option<String> {
        match self {
            Self::BadRequest { detail }
            | Self::Unauthorized { detail }
            | Self::Forbidden { detail, .. }
            | Self::Conflict { detail, .. }
            | Self::UnprocessableEntity { detail, .. }
            | Self::UnsupportedMediaType { detail }
            | Self::ServiceUnavailable { detail } => Some(detail.clone()),
            Self::SsrfBlocked(error) => Some(error.to_string()),
            Self::Import(error) => Some(error.to_string()),
            Self::Ai(error) => Some(error.to_string()),
            Self::Voice(error) => Some(error.to_string()),
            Self::Tts(error) => Some(error.to_string()),
            Self::Billing(error) => Some(error.to_string()),
            Self::PayloadTooLarge { limit_bytes } => {
                Some(format!("request body exceeds {limit_bytes} bytes"))
            }
            Self::NotFound
            | Self::RateLimited { .. }
            | Self::AuthUnavailable
            | Self::Auth(_)
            | Self::Nexus(_)
            | Self::Database(_)
            | Self::Internal => None,
        }
    }

    /// Builds the serializable problem document.
    #[must_use]
    pub fn problem(&self) -> Problem {
        Problem {
            type_uri: "about:blank".to_owned(),
            title: self.title().to_owned(),
            status: self.status().as_u16(),
            code: self.code().to_owned(),
            detail: self.detail(),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();
        if status.is_server_error() {
            // Full diagnostics stay in the log; the caller sees no internals.
            tracing::error!(error = %self, debug = ?self, "request failed");
        }
        let retry_after = match &self {
            Self::RateLimited { retry_after_secs } => Some(*retry_after_secs),
            _ => None,
        };
        let problem = self.problem();
        let mut response = (status, Json(problem)).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        if let Some(seconds) = retry_after {
            if let Ok(value) = HeaderValue::from_str(&seconds.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use axum::body::to_bytes;
    use axum::http::{header, StatusCode};
    use axum::response::IntoResponse;

    use super::AppError;
    use crate::auth::AuthError;
    use crate::import::ImportError;
    use crate::ssrf::SsrfError;

    const BODY_LIMIT: usize = 16 * 1024;

    async fn body_of(error: AppError) -> Result<(StatusCode, String), Box<dyn Error>> {
        let response = error.into_response();
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_owned();
        assert_eq!(content_type, "application/problem+json");
        let bytes = to_bytes(response.into_body(), BODY_LIMIT).await?;
        Ok((status, String::from_utf8(bytes.to_vec())?))
    }

    #[tokio::test]
    async fn rate_limited_maps_to_429_with_retry_after() -> Result<(), Box<dyn Error>> {
        let response = AppError::RateLimited {
            retry_after_secs: 7,
        }
        .into_response();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok()),
            Some("7")
        );
        let (_, body) = body_of(AppError::RateLimited {
            retry_after_secs: 7,
        })
        .await?;
        assert!(body.contains("\"code\":\"RATE_LIMITED\""));
        Ok(())
    }

    #[tokio::test]
    async fn not_found_has_no_detail() -> Result<(), Box<dyn Error>> {
        let (status, body) = body_of(AppError::NotFound).await?;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("\"status\":404"));
        assert!(!body.contains("detail"));
        Ok(())
    }

    #[tokio::test]
    async fn database_errors_never_leak_connection_details() -> Result<(), Box<dyn Error>> {
        let error = sqlx::Error::Configuration(
            "postgres://sazn:hunter2@db.internal/sazn".to_owned().into(),
        );
        let (status, body) = body_of(AppError::Database(error)).await?;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("DATABASE_UNAVAILABLE"));
        assert!(!body.contains("hunter2"));
        assert!(!body.contains("db.internal"));
        Ok(())
    }

    #[tokio::test]
    async fn auth_mapping_fails_closed() -> Result<(), Box<dyn Error>> {
        let (status, _) = body_of(AppError::Auth(AuthError::NotConfigured)).await?;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        let (status, _) = body_of(AppError::Auth(AuthError::MissingToken)).await?;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        Ok(())
    }

    #[tokio::test]
    async fn ssrf_errors_are_client_errors() -> Result<(), Box<dyn Error>> {
        let (status, body) = body_of(AppError::SsrfBlocked(SsrfError::SchemeNotAllowed(
            "http".to_owned(),
        )))
        .await?;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("SSRF_BLOCKED"));
        assert!(body.contains("https only"));
        Ok(())
    }

    #[tokio::test]
    async fn forbidden_carries_the_policy_code() -> Result<(), Box<dyn Error>> {
        let (status, body) = body_of(AppError::Forbidden {
            code: "ENTITLEMENT_REQUIRED",
            detail: "plan does not include this capability".to_owned(),
        })
        .await?;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("ENTITLEMENT_REQUIRED"));
        Ok(())
    }

    #[tokio::test]
    async fn nexus_errors_map_to_the_receipt_path() -> Result<(), Box<dyn Error>> {
        let (status, body) = body_of(AppError::Nexus(sazn_nexus::NexusError::Timeout)).await?;
        assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
        assert!(body.contains("RECEIPT_NOT_SEALED"));

        let rejected = AppError::Nexus(sazn_nexus::NexusError::Rejected {
            code: "KIND_NOT_ALLOWED".to_owned(),
            message: "upstream internal detail".to_owned(),
            retryable: false,
        });
        let (status, body) = body_of(rejected).await?;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        // The sidecar's message is never disclosed to the caller.
        assert!(!body.contains("upstream internal detail"));

        let (status, _) = body_of(AppError::Nexus(sazn_nexus::NexusError::Upstream {
            status: 503,
        }))
        .await?;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        Ok(())
    }

    #[tokio::test]
    async fn import_errors_carry_their_code_and_status() -> Result<(), Box<dyn Error>> {
        let (status, body) = body_of(AppError::Import(ImportError::NoStructuredData)).await?;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("IMPORT_NO_STRUCTURED_DATA"));

        let unsupported = ImportError::UnsupportedContentType("image/png".to_owned());
        let (status, body) = body_of(AppError::Import(unsupported)).await?;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert!(body.contains("IMPORT_UNSUPPORTED_CONTENT_TYPE"));

        let denied = ImportError::RobotsDenied {
            reason: "path `/x` is disallowed".to_owned(),
        };
        let (status, body) = body_of(AppError::Import(denied)).await?;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("IMPORT_ROBOTS_DENIED"));

        let (status, _) = body_of(AppError::Import(ImportError::TooLarge { limit: 10 })).await?;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        Ok(())
    }

    #[tokio::test]
    async fn ai_errors_map_to_typed_statuses() -> Result<(), Box<dyn Error>> {
        use crate::ai::capability::AiError;

        let (status, body) = body_of(AppError::Ai(AiError::Timeout)).await?;
        assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
        assert!(body.contains("AI_TIMEOUT"));

        let over_budget = AiError::BudgetExceeded {
            limit_micro_usd: 10,
            cost_micro_usd: 20,
        };
        let (status, body) = body_of(AppError::Ai(over_budget)).await?;
        assert_eq!(status, StatusCode::PAYMENT_REQUIRED);
        assert!(body.contains("AI_BUDGET_EXCEEDED"));

        let (status, _) = body_of(AppError::Ai(AiError::NotConfigured)).await?;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

        let oversized = AiError::InputTooLarge { limit_bytes: 4 };
        let (status, _) = body_of(AppError::Ai(oversized)).await?;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        Ok(())
    }

    #[tokio::test]
    async fn voice_errors_map_to_typed_statuses() -> Result<(), Box<dyn Error>> {
        use crate::voice::provider::VoiceError;

        let (status, body) = body_of(AppError::Voice(VoiceError::Timeout)).await?;
        assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
        assert!(body.contains("VOICE_TIMEOUT"));

        let (status, body) = body_of(AppError::Voice(VoiceError::LocaleNotSupported)).await?;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("VOICE_LOCALE_UNSUPPORTED"));

        let (status, body) = body_of(AppError::Voice(VoiceError::InvalidResponse)).await?;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert!(body.contains("VOICE_INVALID_RESPONSE"));

        let (status, _) = body_of(AppError::Voice(VoiceError::NotConfigured)).await?;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

        let (status, _) = body_of(AppError::Voice(VoiceError::InputTooLarge {
            limit_bytes: 8,
        }))
        .await?;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        Ok(())
    }

    #[tokio::test]
    async fn tts_errors_map_to_typed_statuses() -> Result<(), Box<dyn Error>> {
        use crate::tts::provider::TtsError;

        let (status, body) = body_of(AppError::Tts(TtsError::Timeout)).await?;
        assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
        assert!(body.contains("TTS_TIMEOUT"));

        let (status, body) = body_of(AppError::Tts(TtsError::LocaleNotSupported)).await?;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("TTS_LOCALE_UNSUPPORTED"));

        let (status, body) = body_of(AppError::Tts(TtsError::EmptyText)).await?;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("TTS_EMPTY_TEXT"));

        let (status, body) = body_of(AppError::Tts(TtsError::InvalidResponse)).await?;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert!(body.contains("TTS_INVALID_RESPONSE"));

        let (status, _) = body_of(AppError::Tts(TtsError::NotConfigured)).await?;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

        let (status, _) =
            body_of(AppError::Tts(TtsError::InputTooLarge { limit_bytes: 8 })).await?;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        Ok(())
    }

    #[tokio::test]
    async fn billing_errors_map_to_typed_statuses() -> Result<(), Box<dyn Error>> {
        use crate::billing::provider::BillingError;

        let (status, body) = body_of(AppError::Billing(BillingError::Timeout)).await?;
        assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
        assert!(body.contains("BILLING_TIMEOUT"));

        let (status, body) = body_of(AppError::Billing(BillingError::InvalidSignature)).await?;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("BILLING_WEBHOOK_INVALID_SIGNATURE"));
        // The detail never echoes a signature, a key or a payload.
        assert!(!body.contains("whsec"));
        assert!(!body.contains("sk_"));

        let (status, body) = body_of(AppError::Billing(BillingError::ExpiredTimestamp)).await?;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("BILLING_WEBHOOK_EXPIRED_TIMESTAMP"));

        let (status, _) = body_of(AppError::Billing(BillingError::NoCustomer)).await?;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, body) = body_of(AppError::Billing(BillingError::NotConfigured)).await?;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("BILLING_NOT_CONFIGURED"));

        let (status, _) = body_of(AppError::Billing(BillingError::PriceNotConfigured)).await?;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

        let (status, _) = body_of(AppError::Billing(BillingError::InvalidResponse)).await?;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        Ok(())
    }

    #[tokio::test]
    async fn unsupported_media_type_is_415() -> Result<(), Box<dyn Error>> {
        let (status, body) = body_of(AppError::UnsupportedMediaType {
            detail: "use application/json".to_owned(),
        })
        .await?;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert!(body.contains("UNSUPPORTED_MEDIA_TYPE"));
        assert!(body.contains("application/json"));
        Ok(())
    }

    #[test]
    fn problem_document_defaults_to_about_blank() {
        let problem = AppError::Internal.problem();
        assert_eq!(problem.type_uri, "about:blank");
        assert_eq!(problem.status, 500);
        assert_eq!(problem.code, "INTERNAL");
        assert!(problem.detail.is_none());
    }
}
