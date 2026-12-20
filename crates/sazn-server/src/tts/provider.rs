//! Provider abstraction for text-to-speech: one trait, a deterministic fake
//! and an HTTP client.
//!
//! The TTS code depends on [`TtsProvider`], never on a concrete transport.
//! Tests use [`FakeTtsProvider`] with scripted replies, so the whole flow is
//! deterministic and offline. The real [`HttpTtsProvider`] talks to a
//! configured speech gateway; its API key comes from environment
//! configuration, is held as a [`Redacted`] value and is never logged.
//!
//! Synthesis happens on the server: the audio comes back, the key never does.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use sazn_core::num::Seconds;
use serde::{Deserialize, Serialize};

use crate::config::Redacted;

/// Longest text one synthesis accepts.
pub const MAX_SPEECH_BYTES: usize = 1_200;
/// Longest base64 audio payload forwarded to the client.
pub const MAX_AUDIO_BASE64_LEN: usize = 1_400_000;
/// Longest accepted speech duration.
pub const MAX_DURATION_S: u32 = 600;
/// Longest locale string accepted from the client.
pub const MAX_LOCALE_LEN: usize = 8;

/// Audio formats the server may return.
pub const MIME_TYPES: [&str; 3] = ["audio/mpeg", "audio/ogg", "audio/wav"];

/// Boxed synthesis future keeping [`TtsProvider`] object-safe.
pub type SpeechFuture<'a> =
    Pin<Box<dyn Future<Output = Result<SpeechAudio, TtsError>> + Send + 'a>>;

/// Synthesizes speech from text. Implementations must be shareable across
/// tasks.
pub trait TtsProvider: Send + Sync {
    /// Synthesizes one text. The caller owns request validation and policy.
    fn synthesize(&self, request: SpeechRequest) -> SpeechFuture<'_>;
}

/// One synthesis request. The locale is validated against the allowlist and
/// the text is capped before it gets here; neither is ever logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechRequest {
    /// Text to speak.
    pub text: String,
    /// Language of the utterance.
    pub locale: TtsLocale,
}

/// One synthesized clip. Never carries the provider key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeechAudio {
    /// Base64-encoded audio payload.
    pub audio_base64: String,
    /// MIME type from [`MIME_TYPES`].
    pub mime_type: String,
    /// Duration in whole seconds.
    pub duration_s: Seconds,
}

impl SpeechAudio {
    /// Validates provider output before it is forwarded to the client.
    ///
    /// # Errors
    ///
    /// Returns [`TtsError::InvalidResponse`] when the payload is empty, over
    /// its cap or not base64, when the MIME type is outside the allowlist, or
    /// when the duration is zero or over its cap.
    pub fn new(
        audio_base64: String,
        mime_type: String,
        duration_s: Seconds,
    ) -> Result<Self, TtsError> {
        if !is_valid_base64(&audio_base64) || audio_base64.len() > MAX_AUDIO_BASE64_LEN {
            return Err(TtsError::InvalidResponse);
        }
        if !MIME_TYPES.contains(&mime_type.as_str()) {
            return Err(TtsError::InvalidResponse);
        }
        if duration_s.value() == 0 || duration_s.value() > MAX_DURATION_S {
            return Err(TtsError::InvalidResponse);
        }
        Ok(Self {
            audio_base64,
            mime_type,
            duration_s,
        })
    }
}

/// Whether `value` is canonical base64 (standard alphabet, padded to a
/// multiple of four). Checking the shape is enough: the client decodes it.
fn is_valid_base64(value: &str) -> bool {
    if value.is_empty() || !value.len().is_multiple_of(4) {
        return false;
    }
    let bytes = value.as_bytes();
    let padding = bytes.iter().rev().take_while(|byte| **byte == b'=').count();
    if padding > 2 {
        return false;
    }
    let Some(body) = bytes.get(..bytes.len().saturating_sub(padding)) else {
        return false;
    };
    !body.is_empty()
        && body
            .iter()
            .all(|byte| matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/'))
}

/// Language of an utterance: the same three locales the UI ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TtsLocale {
    /// Spanish (default).
    Es,
    /// Catalan.
    Ca,
    /// English.
    En,
}

impl TtsLocale {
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
    /// Returns [`TtsError::InputTooLarge`] when the raw string exceeds
    /// [`MAX_LOCALE_LEN`], and [`TtsError::LocaleNotSupported`] for anything
    /// outside the three supported codes.
    pub fn parse(raw: &str) -> Result<Self, TtsError> {
        if raw.len() > MAX_LOCALE_LEN {
            return Err(TtsError::InputTooLarge {
                limit_bytes: MAX_LOCALE_LEN,
            });
        }
        match raw {
            "es" => Ok(Self::Es),
            "ca" => Ok(Self::Ca),
            "en" => Ok(Self::En),
            _ => Err(TtsError::LocaleNotSupported),
        }
    }
}

/// Failures of the speech path. Never carries the API key, the text or the
/// audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TtsError {
    /// The text to speak is empty or whitespace.
    #[error("text to speak is empty")]
    EmptyText,
    /// The client sent a field over its cap.
    #[error("speech input exceeds {limit_bytes} bytes")]
    InputTooLarge {
        /// Configured cap.
        limit_bytes: usize,
    },
    /// The requested locale is outside the allowlist.
    #[error("speech is not available for this locale")]
    LocaleNotSupported,
    /// The provider did not answer in time.
    #[error("speech provider timed out")]
    Timeout,
    /// The provider asked the caller to slow down.
    #[error("speech provider is rate limited")]
    RateLimited,
    /// The provider is unreachable or errored.
    #[error("speech provider is unavailable")]
    Unavailable,
    /// The provider refused the request (bad key or bad payload).
    #[error("speech provider rejected the request")]
    Rejected,
    /// The provider answered with something unparseable or out of bounds.
    #[error("speech provider returned an invalid response")]
    InvalidResponse,
    /// No provider is configured for this deployment.
    #[error("speech provider is not configured")]
    NotConfigured,
}

impl TtsError {
    /// Whether retrying the same request may succeed (one retry is allowed).
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(self, Self::Timeout | Self::RateLimited | Self::Unavailable)
    }

    /// Stable machine-readable code for the problem document.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::EmptyText => "TTS_EMPTY_TEXT",
            Self::InputTooLarge { .. } => "TTS_INPUT_TOO_LARGE",
            Self::LocaleNotSupported => "TTS_LOCALE_UNSUPPORTED",
            Self::Timeout => "TTS_TIMEOUT",
            Self::RateLimited => "TTS_RATE_LIMITED",
            Self::Unavailable => "TTS_UNAVAILABLE",
            Self::Rejected => "TTS_REJECTED",
            Self::InvalidResponse => "TTS_INVALID_RESPONSE",
            Self::NotConfigured => "TTS_NOT_CONFIGURED",
        }
    }
}

/// A scripted reply for [`FakeTtsProvider`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeSpeechReply {
    /// A successful synthesis.
    Audio(SpeechAudio),
    /// A provider failure.
    Error(TtsError),
}

/// Deterministic provider for tests: pops scripted replies in order and
/// records every request it received.
#[derive(Debug, Default)]
pub struct FakeTtsProvider {
    replies: Mutex<VecDeque<FakeSpeechReply>>,
    requests: Mutex<Vec<SpeechRequest>>,
}

impl FakeTtsProvider {
    /// Builds a fake that will answer with `replies` in order.
    #[must_use]
    pub fn new(replies: Vec<FakeSpeechReply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            requests: Mutex::new(Vec::new()),
        }
    }

    /// Every request received so far, in order.
    #[must_use]
    pub fn requested(&self) -> Vec<SpeechRequest> {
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

impl TtsProvider for FakeTtsProvider {
    fn synthesize(&self, request: SpeechRequest) -> SpeechFuture<'_> {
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
                Some(FakeSpeechReply::Audio(audio)) => Ok(audio),
                Some(FakeSpeechReply::Error(error)) => Err(error),
                // An empty script is a test bug, not a silent success.
                None => Err(TtsError::NotConfigured),
            }
        })
    }
}

/// Wire request sent to the speech gateway. Its shape is SAZN's own contract.
#[derive(Debug, Serialize)]
struct WireRequest<'a> {
    text: &'a str,
    locale: &'a str,
}

/// Wire response expected from the speech gateway.
#[derive(Debug, Deserialize)]
struct WireResponse {
    audio_base64: String,
    mime_type: String,
    duration_s: u32,
}

/// HTTP provider for the configured speech gateway.
///
/// The API key lives in a [`Redacted`] wrapper: `Debug` prints
/// `Redacted(<set>)`, and no error path includes it.
pub struct HttpTtsProvider {
    client: reqwest::Client,
    endpoint: String,
    api_key: Redacted,
}

impl std::fmt::Debug for HttpTtsProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpTtsProvider")
            .field("endpoint", &self.endpoint)
            .field("api_key", &self.api_key)
            .finish_non_exhaustive()
    }
}

impl HttpTtsProvider {
    /// Builds the provider against `base_url` (`POST {base}/v1/tts/speech`).
    ///
    /// # Errors
    ///
    /// Returns [`TtsError::Unavailable`] when the TLS client cannot be
    /// constructed.
    pub fn new(base_url: &str, api_key: Redacted, timeout_ms: u64) -> Result<Self, TtsError> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(timeout_ms))
            .build()
            .map_err(|_| TtsError::Unavailable)?;
        let endpoint = format!("{}/v1/tts/speech", base_url.trim_end_matches('/'));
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

    /// Sends one request. Errors are mapped to [`TtsError`] without ever
    /// including the request headers (and therefore the key) or the text.
    async fn send(&self, request: SpeechRequest) -> Result<SpeechAudio, TtsError> {
        let body = WireRequest {
            text: &request.text,
            locale: request.locale.code(),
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
                    TtsError::Timeout
                } else {
                    TtsError::Unavailable
                }
            })?;
        let status = response.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(TtsError::RateLimited);
        }
        if status.is_server_error() {
            return Err(TtsError::Unavailable);
        }
        if !status.is_success() {
            return Err(TtsError::Rejected);
        }
        let parsed: WireResponse = response
            .json()
            .await
            .map_err(|_| TtsError::InvalidResponse)?;
        SpeechAudio::new(
            parsed.audio_base64,
            parsed.mime_type,
            Seconds::new(parsed.duration_s),
        )
    }
}

impl TtsProvider for HttpTtsProvider {
    fn synthesize(&self, request: SpeechRequest) -> SpeechFuture<'_> {
        Box::pin(self.send(request))
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::num::Seconds;

    use super::{
        FakeSpeechReply, FakeTtsProvider, SpeechAudio, SpeechRequest, TtsError, TtsLocale,
        TtsProvider, MAX_AUDIO_BASE64_LEN, MAX_DURATION_S, MAX_LOCALE_LEN,
    };
    use crate::config::Redacted;

    fn audio() -> SpeechAudio {
        SpeechAudio {
            audio_base64: "QUJD".to_owned(),
            mime_type: "audio/mpeg".to_owned(),
            duration_s: Seconds::new(3),
        }
    }

    fn request() -> SpeechRequest {
        SpeechRequest {
            text: "Sofríe la cebolla".to_owned(),
            locale: TtsLocale::Es,
        }
    }

    #[tokio::test]
    async fn fake_pops_replies_in_order_and_records_requests() {
        let fake = FakeTtsProvider::new(vec![
            FakeSpeechReply::Audio(audio()),
            FakeSpeechReply::Error(TtsError::Timeout),
        ]);
        assert_eq!(fake.synthesize(request()).await, Ok(audio()));
        assert_eq!(fake.synthesize(request()).await, Err(TtsError::Timeout));
        assert_eq!(fake.requested().len(), 2);
        assert_eq!(fake.remaining(), 0);
        // An exhausted script fails loudly instead of returning silence.
        assert_eq!(
            fake.synthesize(request()).await,
            Err(TtsError::NotConfigured)
        );
    }

    #[test]
    fn only_transient_errors_are_retryable() {
        assert!(TtsError::Timeout.is_retryable());
        assert!(TtsError::RateLimited.is_retryable());
        assert!(TtsError::Unavailable.is_retryable());
        assert!(!TtsError::Rejected.is_retryable());
        assert!(!TtsError::InvalidResponse.is_retryable());
        assert!(!TtsError::NotConfigured.is_retryable());
        assert!(!TtsError::LocaleNotSupported.is_retryable());
        assert!(!TtsError::EmptyText.is_retryable());
        assert!(!TtsError::InputTooLarge { limit_bytes: 8 }.is_retryable());
    }

    #[test]
    fn every_error_has_a_distinct_stable_code() {
        let all = [
            TtsError::EmptyText,
            TtsError::InputTooLarge { limit_bytes: 8 },
            TtsError::LocaleNotSupported,
            TtsError::Timeout,
            TtsError::RateLimited,
            TtsError::Unavailable,
            TtsError::Rejected,
            TtsError::InvalidResponse,
            TtsError::NotConfigured,
        ];
        let mut codes: Vec<&str> = all.iter().map(|error| error.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
        assert!(codes.iter().all(|code| code.starts_with("TTS_")));
    }

    #[test]
    fn locale_parsing_is_an_allowlist_with_a_length_cap() {
        for locale in TtsLocale::ALL {
            assert_eq!(TtsLocale::parse(locale.code()), Ok(locale));
        }
        assert_eq!(TtsLocale::parse("fr"), Err(TtsError::LocaleNotSupported));
        assert_eq!(TtsLocale::parse(""), Err(TtsError::LocaleNotSupported));
        let oversized = "e".repeat(MAX_LOCALE_LEN.saturating_add(1));
        assert_eq!(
            TtsLocale::parse(&oversized),
            Err(TtsError::InputTooLarge {
                limit_bytes: MAX_LOCALE_LEN
            })
        );
    }

    #[test]
    fn provider_output_is_validated_before_it_reaches_the_client() {
        assert!(
            SpeechAudio::new("QUJD".to_owned(), "audio/ogg".to_owned(), Seconds::new(1)).is_ok()
        );
        // Empty, unpadded, non-multiple-of-four and non-base64 payloads.
        for bad in [
            String::new(),
            "QUJ".to_owned(),
            "QUJDQ".to_owned(),
            "QU=D".to_owned(),
            "====".to_owned(),
            "QUJD====".to_owned(),
            "a<b>".to_owned(),
        ] {
            assert_eq!(
                SpeechAudio::new(bad.clone(), "audio/mpeg".to_owned(), Seconds::new(1)),
                Err(TtsError::InvalidResponse),
                "{bad}"
            );
        }
        // Payload over the cap.
        let oversized = format!("{}{}", "A".repeat(MAX_AUDIO_BASE64_LEN), "AAAA");
        assert_eq!(
            SpeechAudio::new(oversized, "audio/mpeg".to_owned(), Seconds::new(1)),
            Err(TtsError::InvalidResponse)
        );
        // MIME outside the allowlist.
        for mime in ["text/html", "", "audio/flac"] {
            assert_eq!(
                SpeechAudio::new("QUJD".to_owned(), mime.to_owned(), Seconds::new(1)),
                Err(TtsError::InvalidResponse),
                "{mime}"
            );
        }
        // Duration must be a positive instant within the cap.
        assert_eq!(
            SpeechAudio::new("QUJD".to_owned(), "audio/wav".to_owned(), Seconds::new(0)),
            Err(TtsError::InvalidResponse)
        );
        assert_eq!(
            SpeechAudio::new(
                "QUJD".to_owned(),
                "audio/wav".to_owned(),
                Seconds::new(MAX_DURATION_S.saturating_add(1))
            ),
            Err(TtsError::InvalidResponse)
        );
    }

    #[test]
    fn http_provider_debug_never_prints_the_key() {
        let provider = super::HttpTtsProvider::new(
            "https://speech.example.com",
            Redacted::new("tk-super-secret".to_owned()),
            1_000,
        );
        assert!(provider.is_ok());
        let Ok(provider) = provider else { return };
        assert_eq!(
            provider.endpoint(),
            "https://speech.example.com/v1/tts/speech"
        );
        let rendered = format!("{provider:?}");
        assert!(!rendered.contains("tk-super-secret"));
        assert!(rendered.contains("Redacted"));
    }
}
