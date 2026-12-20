//! Text-to-speech for Cook Mode steps (BLUEPRINT §7.1, R15).
//!
//! Two paths, split by the architecture:
//!
//! - Browser synthesis: the client reads the step with the device's own
//!   speech engine. It is free, works offline and no audio leaves the device;
//!   it is the path the Cook Mode affordance uses (`sazn-web::cook::speak`).
//! - Server synthesis (this module): the text goes to a configured speech
//!   gateway and only the audio comes back. The provider key never leaves
//!   this process. It is metered by the same voice allowance and credit
//!   balance as the conversational voice path.
//!
//! Provider access goes through [`TtsProvider`]: a deterministic fake for
//! tests and an HTTP implementation behind configuration.

pub mod provider;

use std::sync::Arc;

use crate::config::AppConfig;
use crate::tts::provider::{
    HttpTtsProvider, SpeechAudio, SpeechRequest, TtsError, TtsLocale, TtsProvider, MAX_SPEECH_BYTES,
};

/// A speech service backed by one provider.
pub struct TtsService {
    provider: Arc<dyn TtsProvider>,
}

impl TtsService {
    /// Builds a service from its provider.
    #[must_use]
    pub fn new(provider: Arc<dyn TtsProvider>) -> Self {
        Self { provider }
    }

    /// Builds the service from configuration, or `None` when no speech
    /// provider is configured: TTS is optional and Cook Mode keeps reading
    /// steps with the browser synthesizer.
    ///
    /// # Errors
    ///
    /// Returns [`TtsError::Unavailable`] when the HTTP client cannot be
    /// built.
    pub fn from_config(config: &AppConfig) -> Result<Option<Self>, TtsError> {
        let Some(settings) = &config.tts_provider else {
            return Ok(None);
        };
        let provider = HttpTtsProvider::new(
            &settings.base_url,
            settings.api_key.clone(),
            config.tts_timeout_ms,
        )?;
        Ok(Some(Self::new(Arc::new(provider))))
    }

    /// Synthesizes one short text in `locale`.
    ///
    /// # Errors
    ///
    /// Returns [`TtsError`] for empty or oversized text, provider failure,
    /// timeout or malformed output.
    pub async fn synthesize(&self, text: &str, locale: TtsLocale) -> Result<SpeechAudio, TtsError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(TtsError::EmptyText);
        }
        if text.len() > MAX_SPEECH_BYTES {
            return Err(TtsError::InputTooLarge {
                limit_bytes: MAX_SPEECH_BYTES,
            });
        }
        self.provider
            .synthesize(SpeechRequest {
                text: text.to_owned(),
                locale,
            })
            .await
    }
}

impl std::fmt::Debug for TtsService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TtsService").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sazn_core::num::Seconds;

    use super::provider::{
        FakeSpeechReply, FakeTtsProvider, SpeechAudio, TtsError, TtsLocale, MAX_SPEECH_BYTES,
    };
    use super::TtsService;
    use crate::config::AppConfig;

    fn audio() -> SpeechAudio {
        SpeechAudio {
            audio_base64: "QUJD".to_owned(),
            mime_type: "audio/mpeg".to_owned(),
            duration_s: Seconds::new(4),
        }
    }

    fn service(replies: Vec<FakeSpeechReply>) -> TtsService {
        TtsService::new(Arc::new(FakeTtsProvider::new(replies)))
    }

    #[tokio::test]
    async fn happy_path_synthesizes_and_trims() {
        let fake = Arc::new(FakeTtsProvider::new(vec![FakeSpeechReply::Audio(audio())]));
        let service = TtsService::new(fake.clone());
        assert_eq!(
            service
                .synthesize("  Sofríe la cebolla  ", TtsLocale::Ca)
                .await,
            Ok(audio())
        );
        let requests = fake.requested();
        assert_eq!(requests.len(), 1);
        let Some(request) = requests.first() else {
            return;
        };
        assert_eq!(request.text, "Sofríe la cebolla");
        assert_eq!(request.locale, TtsLocale::Ca);
    }

    #[tokio::test]
    async fn provider_errors_are_mapped_not_swallowed() {
        let service = service(vec![
            FakeSpeechReply::Error(TtsError::Timeout),
            FakeSpeechReply::Error(TtsError::Rejected),
        ]);
        assert_eq!(
            service.synthesize("hola", TtsLocale::Es).await,
            Err(TtsError::Timeout)
        );
        assert_eq!(
            service.synthesize("hola", TtsLocale::En).await,
            Err(TtsError::Rejected)
        );
    }

    #[tokio::test]
    async fn malformed_provider_output_surfaces_as_invalid_response() {
        // The fake can only return validated audio, so malformed output is
        // modeled as the error the HTTP provider maps it to.
        let service = service(vec![FakeSpeechReply::Error(TtsError::InvalidResponse)]);
        assert_eq!(
            service.synthesize("hola", TtsLocale::Es).await,
            Err(TtsError::InvalidResponse)
        );
    }

    #[tokio::test]
    async fn empty_and_oversized_text_never_reach_the_provider() {
        let fake = Arc::new(FakeTtsProvider::new(vec![FakeSpeechReply::Audio(audio())]));
        let service = TtsService::new(fake.clone());
        assert_eq!(
            service.synthesize("   ", TtsLocale::Es).await,
            Err(TtsError::EmptyText)
        );
        let oversized = "a".repeat(MAX_SPEECH_BYTES.saturating_add(1));
        assert_eq!(
            service.synthesize(&oversized, TtsLocale::Es).await,
            Err(TtsError::InputTooLarge {
                limit_bytes: MAX_SPEECH_BYTES
            })
        );
        assert_eq!(fake.requested(), Vec::new());
    }

    #[test]
    fn tts_is_disabled_when_no_provider_is_configured() {
        let config = AppConfig::default();
        assert!(matches!(TtsService::from_config(&config), Ok(None)));
    }

    #[test]
    fn debug_never_prints_the_audio() {
        let rendered = format!("{:?}", service(Vec::new()));
        assert!(rendered.contains("TtsService"));
        assert!(!rendered.contains("QUJD"));
    }
}
