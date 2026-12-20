//! Voice in Cook Mode: ephemeral Live API credentials.
//!
//! Voice has two halves (DESIGN A.5.2). Local grammar commands (`siguiente`,
//! `atrás`, `temporizador`) run in the client with no network at all. The
//! conversational path runs on the server (RS-19): this module mints a
//! short-lived, model-scoped token per session so the client can open a Live
//! API connection without ever holding the provider key.
//!
//! Provider access goes through [`LiveTokenProvider`]: a deterministic fake
//! for tests and an HTTP implementation behind configuration.

pub mod provider;

use std::sync::Arc;

use sazn_core::num::Seconds;

use crate::config::AppConfig;
use crate::voice::provider::{
    EphemeralToken, HttpLiveProvider, LiveTokenProvider, LiveTokenRequest, VoiceError, VoiceLocale,
};

/// Model the live voice credential is scoped to.
pub const DEFAULT_LIVE_MODEL: &str = "sazn-live-1";
/// How long a minted token can be used to start a session.
pub const LIVE_TOKEN_TTL: Seconds = Seconds::new(120);
/// Maximum duration of the session it opens.
pub const LIVE_SESSION_MAX: Seconds = Seconds::new(600);

/// What every mint asks for, minus the locale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceSettings {
    /// Model the credential is scoped to.
    pub model: String,
    /// How long the token can be used to start a session.
    pub token_ttl: Seconds,
    /// Maximum duration of the session it opens.
    pub session_max: Seconds,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            model: DEFAULT_LIVE_MODEL.to_owned(),
            token_ttl: LIVE_TOKEN_TTL,
            session_max: LIVE_SESSION_MAX,
        }
    }
}

/// Mints ephemeral Live API credentials with a given provider.
pub struct VoiceService {
    provider: Arc<dyn LiveTokenProvider>,
    settings: VoiceSettings,
}

impl VoiceService {
    /// Builds a service from its parts.
    #[must_use]
    pub fn new(provider: Arc<dyn LiveTokenProvider>, settings: VoiceSettings) -> Self {
        Self { provider, settings }
    }

    /// Builds the service from configuration, or `None` when no voice
    /// provider is configured: voice is optional and Cook Mode keeps working
    /// with local commands only.
    ///
    /// # Errors
    ///
    /// Returns [`VoiceError::Unavailable`] when the HTTP client cannot be
    /// built.
    pub fn from_config(config: &AppConfig) -> Result<Option<Self>, VoiceError> {
        let Some(settings) = &config.voice_provider else {
            return Ok(None);
        };
        let provider = HttpLiveProvider::new(
            &settings.base_url,
            settings.api_key.clone(),
            config.voice_timeout_ms,
        )?;
        Ok(Some(Self::new(
            Arc::new(provider),
            VoiceSettings::default(),
        )))
    }

    /// What every mint asks for.
    #[must_use]
    pub fn settings(&self) -> &VoiceSettings {
        &self.settings
    }

    /// Mints one ephemeral credential for `locale`.
    ///
    /// # Errors
    ///
    /// Returns [`VoiceError`] for provider failure, timeout, malformed output
    /// or a deployment without a provider.
    pub async fn mint(&self, locale: VoiceLocale) -> Result<EphemeralToken, VoiceError> {
        self.provider
            .mint(LiveTokenRequest {
                locale,
                model: self.settings.model.clone(),
                token_ttl: self.settings.token_ttl,
                session_max: self.settings.session_max,
            })
            .await
    }
}

impl std::fmt::Debug for VoiceService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceService")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sazn_core::num::Seconds;

    use super::provider::{FakeLiveProvider, FakeTokenReply};
    use super::{
        provider::{EphemeralToken, VoiceError, VoiceLocale},
        VoiceService, VoiceSettings, DEFAULT_LIVE_MODEL, LIVE_SESSION_MAX, LIVE_TOKEN_TTL,
    };
    use crate::config::AppConfig;

    fn token() -> EphemeralToken {
        EphemeralToken {
            token: "eph-abc".to_owned(),
            expires_at_epoch_s: 1_700_000_120,
            model: DEFAULT_LIVE_MODEL.to_owned(),
        }
    }

    fn service(replies: Vec<FakeTokenReply>) -> VoiceService {
        VoiceService::new(
            Arc::new(FakeLiveProvider::new(replies)),
            VoiceSettings::default(),
        )
    }

    #[tokio::test]
    async fn happy_path_mints_a_scoped_token() {
        let service = service(vec![FakeTokenReply::Token(token())]);
        assert_eq!(service.mint(VoiceLocale::Ca).await, Ok(token()));
        assert_eq!(service.settings().model, DEFAULT_LIVE_MODEL);
        assert_eq!(service.settings().token_ttl, LIVE_TOKEN_TTL);
        assert_eq!(service.settings().session_max, LIVE_SESSION_MAX);
    }

    #[tokio::test]
    async fn provider_errors_are_mapped_not_swallowed() {
        let service = service(vec![
            FakeTokenReply::Error(VoiceError::Timeout),
            FakeTokenReply::Error(VoiceError::Rejected),
        ]);
        assert_eq!(
            service.mint(VoiceLocale::Es).await,
            Err(VoiceError::Timeout)
        );
        assert_eq!(
            service.mint(VoiceLocale::En).await,
            Err(VoiceError::Rejected)
        );
    }

    #[tokio::test]
    async fn malformed_provider_output_surfaces_as_invalid_response() {
        // The fake can only return a validated token, so malformed output is
        // modeled as the error the HTTP provider maps it to.
        let service = service(vec![FakeTokenReply::Error(VoiceError::InvalidResponse)]);
        assert_eq!(
            service.mint(VoiceLocale::Es).await,
            Err(VoiceError::InvalidResponse)
        );
    }

    #[tokio::test]
    async fn the_request_carries_the_locale_model_and_bounds() {
        let fake = Arc::new(FakeLiveProvider::new(vec![FakeTokenReply::Token(token())]));
        let service = VoiceService::new(
            fake.clone(),
            VoiceSettings {
                model: "test-live".to_owned(),
                token_ttl: Seconds::new(30),
                session_max: Seconds::new(90),
            },
        );
        assert!(service.mint(VoiceLocale::En).await.is_ok());
        let requests = fake.requested();
        assert_eq!(requests.len(), 1);
        let Some(request) = requests.first() else {
            return;
        };
        assert_eq!(request.locale, VoiceLocale::En);
        assert_eq!(request.model, "test-live");
        assert_eq!(request.token_ttl, Seconds::new(30));
        assert_eq!(request.session_max, Seconds::new(90));
    }

    #[test]
    fn voice_is_disabled_when_no_provider_is_configured() {
        let config = AppConfig::default();
        assert!(matches!(VoiceService::from_config(&config), Ok(None)));
    }

    #[test]
    fn debug_never_prints_credentials() {
        let rendered = format!("{:?}", service(Vec::new()));
        assert!(rendered.contains("VoiceService"));
        assert!(!rendered.contains("eph-abc"));
    }
}
