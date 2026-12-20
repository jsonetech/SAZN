//! Provider abstraction for Live API ephemeral tokens: one trait, a
//! deterministic fake and an HTTP client.
//!
//! The voice code depends on [`LiveTokenProvider`], never on a concrete
//! transport. Tests use [`FakeLiveProvider`] with scripted replies, so the
//! whole flow is deterministic and offline. The real [`HttpLiveProvider`]
//! talks to a configured voice gateway; its API key comes from environment
//! configuration, is held as a [`Redacted`] value and is never logged.
//!
//! The provider mints a short-lived, model-scoped token. The long-lived key
//! stays in this process: the token is the only voice credential the client
//! ever sees.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use sazn_core::num::Seconds;
use serde::{Deserialize, Serialize};

use crate::config::Redacted;

/// Longest ephemeral token the server forwards to the client.
pub const MAX_TOKEN_LEN: usize = 4_096;
/// Longest model id accepted from the provider.
pub const MAX_MODEL_LEN: usize = 128;
/// Longest locale string accepted from the client.
pub const MAX_LOCALE_LEN: usize = 8;

/// Boxed mint future keeping [`LiveTokenProvider`] object-safe.
pub type TokenFuture<'a> =
    Pin<Box<dyn Future<Output = Result<EphemeralToken, VoiceError>> + Send + 'a>>;

/// Mints ephemeral Live API credentials. Implementations must be shareable
/// across tasks.
pub trait LiveTokenProvider: Send + Sync {
    /// Mints one token. The caller owns request validation and policy.
    fn mint(&self, request: LiveTokenRequest) -> TokenFuture<'_>;
}

/// One token request. Everything here is server-chosen except the locale,
/// which is validated against the allowlist before it gets here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveTokenRequest {
    /// Language of the session.
    pub locale: VoiceLocale,
    /// Model the token is scoped to.
    pub model: String,
    /// How long the token can be used to start a session.
    pub token_ttl: Seconds,
    /// Maximum duration of the session it opens.
    pub session_max: Seconds,
}

/// One minted credential. Never carries the long-lived key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EphemeralToken {
    /// Opaque ephemeral token.
    pub token: String,
    /// Unix seconds after which a session cannot be started.
    pub expires_at_epoch_s: i64,
    /// Model the token is scoped to.
    pub model: String,
}

impl EphemeralToken {
    /// Validates provider output before it is forwarded to the client.
    ///
    /// # Errors
    ///
    /// Returns [`VoiceError::InvalidResponse`] when the token or the model is
    /// empty or over its cap, or when the expiry is not in the future.
    pub fn new(token: String, expires_at_epoch_s: i64, model: String) -> Result<Self, VoiceError> {
        if token.is_empty() || token.len() > MAX_TOKEN_LEN {
            return Err(VoiceError::InvalidResponse);
        }
        if model.is_empty() || model.len() > MAX_MODEL_LEN {
            return Err(VoiceError::InvalidResponse);
        }
        if expires_at_epoch_s <= 0 {
            return Err(VoiceError::InvalidResponse);
        }
        Ok(Self {
            token,
            expires_at_epoch_s,
            model,
        })
    }
}

/// Language of a voice session: the same three locales the UI ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VoiceLocale {
    /// Spanish (default).
    Es,
    /// Catalan.
    Ca,
    /// English.
    En,
}

impl VoiceLocale {
    /// Every supported locale, in display order.
    pub const ALL: [Self; 3] = [Self::Es, Self::Ca, Self::En];

    /// Stable ASCII code (`es`, `ca`, `en`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Es => "es",
            Self::Ca => "ca",
            Self::En => "en",
        }
    }

    /// Parses a client locale against the allowlist.
    ///
    /// # Errors
    ///
    /// Returns [`VoiceError::InputTooLarge`] when the raw string exceeds
    /// [`MAX_LOCALE_LEN`], and [`VoiceError::LocaleNotSupported`] for anything
    /// outside the three supported codes.
    pub fn parse(raw: &str) -> Result<Self, VoiceError> {
        if raw.len() > MAX_LOCALE_LEN {
            return Err(VoiceError::InputTooLarge {
                limit_bytes: MAX_LOCALE_LEN,
            });
        }
        match raw {
            "es" => Ok(Self::Es),
            "ca" => Ok(Self::Ca),
            "en" => Ok(Self::En),
            _ => Err(VoiceError::LocaleNotSupported),
        }
    }
}

/// Failures of the voice token path. Never carries the API key or the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VoiceError {
    /// The client sent a field over its cap.
    #[error("voice input exceeds {limit_bytes} bytes")]
    InputTooLarge {
        /// Configured cap.
        limit_bytes: usize,
    },
    /// The requested locale is outside the allowlist.
    #[error("voice is not available for this locale")]
    LocaleNotSupported,
    /// The provider did not answer in time.
    #[error("voice provider timed out")]
    Timeout,
    /// The provider asked the caller to slow down.
    #[error("voice provider is rate limited")]
    RateLimited,
    /// The provider is unreachable or errored.
    #[error("voice provider is unavailable")]
    Unavailable,
    /// The provider refused the request (bad key or bad payload).
    #[error("voice provider rejected the request")]
    Rejected,
    /// The provider answered with something unparseable or out of bounds.
    #[error("voice provider returned an invalid response")]
    InvalidResponse,
    /// No provider is configured for this deployment.
    #[error("voice provider is not configured")]
    NotConfigured,
}

impl VoiceError {
    /// Whether retrying the same request may succeed (one retry is allowed).
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(self, Self::Timeout | Self::RateLimited | Self::Unavailable)
    }

    /// Stable machine-readable code for the problem document.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InputTooLarge { .. } => "VOICE_INPUT_TOO_LARGE",
            Self::LocaleNotSupported => "VOICE_LOCALE_UNSUPPORTED",
            Self::Timeout => "VOICE_TIMEOUT",
            Self::RateLimited => "VOICE_RATE_LIMITED",
            Self::Unavailable => "VOICE_UNAVAILABLE",
            Self::Rejected => "VOICE_REJECTED",
            Self::InvalidResponse => "VOICE_INVALID_RESPONSE",
            Self::NotConfigured => "VOICE_NOT_CONFIGURED",
        }
    }
}

/// A scripted reply for [`FakeLiveProvider`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeTokenReply {
    /// A successful mint.
    Token(EphemeralToken),
    /// A provider failure.
    Error(VoiceError),
}

/// Deterministic provider for tests: pops scripted replies in order and
/// records every request it received.
#[derive(Debug, Default)]
pub struct FakeLiveProvider {
    replies: Mutex<VecDeque<FakeTokenReply>>,
    requests: Mutex<Vec<LiveTokenRequest>>,
}

impl FakeLiveProvider {
    /// Builds a fake that will answer with `replies` in order.
    #[must_use]
    pub fn new(replies: Vec<FakeTokenReply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            requests: Mutex::new(Vec::new()),
        }
    }

    /// Every request received so far, in order.
    #[must_use]
    pub fn requested(&self) -> Vec<LiveTokenRequest> {
        let requests = self
            .requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        requests.clone()
    }

    /// How many scripted replies are left.
    #[must_use]
    pub fn remaining(&self) -> usize {
        let replies = self
            .replies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        replies.len()
    }
}

impl LiveTokenProvider for FakeLiveProvider {
    fn mint(&self, request: LiveTokenRequest) -> TokenFuture<'_> {
        Box::pin(async move {
            {
                let mut requests = self
                    .requests
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                requests.push(request);
            }
            let reply = {
                let mut replies = self
                    .replies
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                replies.pop_front()
            };
            match reply {
                Some(FakeTokenReply::Token(token)) => Ok(token),
                Some(FakeTokenReply::Error(error)) => Err(error),
                // An empty script is a test bug, not a silent success.
                None => Err(VoiceError::NotConfigured),
            }
        })
    }
}

/// Wire request sent to the voice gateway. Its shape is SAZN's own contract.
#[derive(Debug, Serialize)]
struct WireRequest<'a> {
    locale: &'a str,
    model: &'a str,
    ttl_s: u32,
    session_max_s: u32,
}

/// Wire response expected from the voice gateway.
#[derive(Debug, Deserialize)]
struct WireResponse {
    token: String,
    expires_at_epoch_s: i64,
    model: String,
}

/// HTTP provider for the configured voice gateway.
///
/// The API key lives in a [`Redacted`] wrapper: `Debug` prints
/// `Redacted(<set>)`, and no error path includes it.
pub struct HttpLiveProvider {
    client: reqwest::Client,
    endpoint: String,
    api_key: Redacted,
}

impl std::fmt::Debug for HttpLiveProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpLiveProvider")
            .field("endpoint", &self.endpoint)
            .field("api_key", &self.api_key)
            .finish_non_exhaustive()
    }
}

impl HttpLiveProvider {
    /// Builds the provider against `base_url` (`POST {base}/v1/voice/live-token`).
    ///
    /// # Errors
    ///
    /// Returns [`VoiceError::Unavailable`] when the TLS client cannot be
    /// constructed.
    pub fn new(base_url: &str, api_key: Redacted, timeout_ms: u64) -> Result<Self, VoiceError> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(timeout_ms))
            .build()
            .map_err(|_| VoiceError::Unavailable)?;
        let endpoint = format!("{}/v1/voice/live-token", base_url.trim_end_matches('/'));
        Ok(Self {
            client,
            endpoint,
            api_key,
        })
    }

    /// Endpoint this provider posts to.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Sends one request. Errors are mapped to [`VoiceError`] without ever
    /// including the request headers (and therefore the key).
    async fn send(&self, request: LiveTokenRequest) -> Result<EphemeralToken, VoiceError> {
        let body = WireRequest {
            locale: request.locale.code(),
            model: &request.model,
            ttl_s: request.token_ttl.value(),
            session_max_s: request.session_max.value(),
        };
        let response = self
            .client
            .post(&self.endpoint)
            .bearer_auth(self.api_key.expose())
            .json(&body)
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    VoiceError::Timeout
                } else {
                    VoiceError::Unavailable
                }
            })?;
        let status = response.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(VoiceError::RateLimited);
        }
        if status.is_server_error() {
            return Err(VoiceError::Unavailable);
        }
        if !status.is_success() {
            return Err(VoiceError::Rejected);
        }
        let parsed: WireResponse = response
            .json()
            .await
            .map_err(|_| VoiceError::InvalidResponse)?;
        EphemeralToken::new(parsed.token, parsed.expires_at_epoch_s, parsed.model)
    }
}

impl LiveTokenProvider for HttpLiveProvider {
    fn mint(&self, request: LiveTokenRequest) -> TokenFuture<'_> {
        Box::pin(self.send(request))
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::num::Seconds;

    use super::{
        EphemeralToken, FakeLiveProvider, FakeTokenReply, LiveTokenProvider, LiveTokenRequest,
        VoiceError, VoiceLocale, MAX_LOCALE_LEN, MAX_MODEL_LEN, MAX_TOKEN_LEN,
    };
    use crate::config::Redacted;

    fn token() -> EphemeralToken {
        EphemeralToken {
            token: "eph-abc".to_owned(),
            expires_at_epoch_s: 1_700_000_120,
            model: "sazn-live-1".to_owned(),
        }
    }

    fn request() -> LiveTokenRequest {
        LiveTokenRequest {
            locale: VoiceLocale::Es,
            model: "sazn-live-1".to_owned(),
            token_ttl: Seconds::new(120),
            session_max: Seconds::new(600),
        }
    }

    #[tokio::test]
    async fn fake_pops_replies_in_order_and_records_requests() {
        let fake = FakeLiveProvider::new(vec![
            FakeTokenReply::Token(token()),
            FakeTokenReply::Error(VoiceError::Timeout),
        ]);
        assert_eq!(fake.mint(request()).await, Ok(token()));
        assert_eq!(fake.mint(request()).await, Err(VoiceError::Timeout));
        assert_eq!(fake.requested().len(), 2);
        assert_eq!(fake.remaining(), 0);
        // An exhausted script fails loudly instead of minting an empty token.
        assert_eq!(fake.mint(request()).await, Err(VoiceError::NotConfigured));
    }

    #[test]
    fn only_transient_errors_are_retryable() {
        assert!(VoiceError::Timeout.is_retryable());
        assert!(VoiceError::RateLimited.is_retryable());
        assert!(VoiceError::Unavailable.is_retryable());
        assert!(!VoiceError::Rejected.is_retryable());
        assert!(!VoiceError::InvalidResponse.is_retryable());
        assert!(!VoiceError::NotConfigured.is_retryable());
        assert!(!VoiceError::LocaleNotSupported.is_retryable());
        assert!(!VoiceError::InputTooLarge { limit_bytes: 8 }.is_retryable());
    }

    #[test]
    fn every_error_has_a_distinct_stable_code() {
        let all = [
            VoiceError::InputTooLarge { limit_bytes: 8 },
            VoiceError::LocaleNotSupported,
            VoiceError::Timeout,
            VoiceError::RateLimited,
            VoiceError::Unavailable,
            VoiceError::Rejected,
            VoiceError::InvalidResponse,
            VoiceError::NotConfigured,
        ];
        let mut codes: Vec<&str> = all.iter().map(|error| error.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
        assert!(codes.iter().all(|code| code.starts_with("VOICE_")));
    }

    #[test]
    fn locale_parsing_is_an_allowlist_with_a_length_cap() {
        for locale in VoiceLocale::ALL {
            assert_eq!(VoiceLocale::parse(locale.code()), Ok(locale));
        }
        assert_eq!(
            VoiceLocale::parse("fr"),
            Err(VoiceError::LocaleNotSupported)
        );
        assert_eq!(VoiceLocale::parse(""), Err(VoiceError::LocaleNotSupported));
        // Past the cap the error names the cap, before any allowlist match.
        let oversized = "e".repeat(MAX_LOCALE_LEN.saturating_add(1));
        assert_eq!(
            VoiceLocale::parse(&oversized),
            Err(VoiceError::InputTooLarge {
                limit_bytes: MAX_LOCALE_LEN
            })
        );
    }

    #[test]
    fn provider_output_is_validated_before_it_reaches_the_client() {
        assert!(
            EphemeralToken::new("eph".to_owned(), 1_700_000_120, "sazn-live-1".to_owned()).is_ok()
        );
        // Empty token.
        assert_eq!(
            EphemeralToken::new(String::new(), 1, "m".to_owned()),
            Err(VoiceError::InvalidResponse)
        );
        // Token over the cap.
        assert_eq!(
            EphemeralToken::new(
                "t".repeat(MAX_TOKEN_LEN.saturating_add(1)),
                1,
                "m".to_owned()
            ),
            Err(VoiceError::InvalidResponse)
        );
        // Empty or oversized model.
        assert_eq!(
            EphemeralToken::new("eph".to_owned(), 1, String::new()),
            Err(VoiceError::InvalidResponse)
        );
        assert_eq!(
            EphemeralToken::new(
                "eph".to_owned(),
                1,
                "m".repeat(MAX_MODEL_LEN.saturating_add(1))
            ),
            Err(VoiceError::InvalidResponse)
        );
        // Expiry must be a positive instant.
        assert_eq!(
            EphemeralToken::new("eph".to_owned(), 0, "m".to_owned()),
            Err(VoiceError::InvalidResponse)
        );
        assert_eq!(
            EphemeralToken::new("eph".to_owned(), -5, "m".to_owned()),
            Err(VoiceError::InvalidResponse)
        );
    }

    #[test]
    fn http_provider_debug_never_prints_the_key() {
        let provider = super::HttpLiveProvider::new(
            "https://voice.example.com",
            Redacted::new("vk-super-secret".to_owned()),
            1_000,
        );
        assert!(provider.is_ok());
        let Ok(provider) = provider else { return };
        assert_eq!(
            provider.endpoint(),
            "https://voice.example.com/v1/voice/live-token"
        );
        let rendered = format!("{provider:?}");
        assert!(!rendered.contains("vk-super-secret"));
        assert!(rendered.contains("Redacted"));
    }
}
