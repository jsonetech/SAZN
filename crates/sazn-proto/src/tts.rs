//! Client-safe text-to-speech DTOs.
//!
//! Cook Mode reads steps aloud (BLUEPRINT §7.1, R15). The device synthesizer
//! is the offline path; the server endpoint is the metered path for clients
//! with a session. Nothing here carries a provider key: the server synthesizes
//! and the client only receives the audio.

use alloc::string::String;

use sazn_core::num::Seconds;
use serde::{Deserialize, Serialize};

/// Request to read a short text aloud.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TtsRequest {
    /// Text to speak. The server caps its length and never logs it.
    pub text: String,
    /// UI locale code (`es`, `ca`, `en`). The server validates the allowlist.
    pub locale: String,
}

/// Synthesized speech returned to the client.
///
/// The audio is the only payload: the provider key and the request text stay
/// on the server, and the client never synthesizes on its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TtsSpeech {
    /// Base64-encoded audio payload.
    pub audio_base64: String,
    /// MIME type of the payload, one of [`Self::MIME_TYPES`].
    pub mime_type: String,
    /// Duration in whole seconds.
    pub duration_s: Seconds,
}

impl TtsSpeech {
    /// Audio formats a client may play.
    pub const MIME_TYPES: [&'static str; 3] = ["audio/mpeg", "audio/ogg", "audio/wav"];

    /// Whether [`Self::mime_type`] is one the client can play.
    #[must_use]
    pub fn mime_type_allowed(&self) -> bool {
        Self::MIME_TYPES.contains(&self.mime_type.as_str())
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::num::Seconds;

    use super::{TtsRequest, TtsSpeech};

    #[test]
    fn a_request_round_trips_through_json() {
        let request = TtsRequest {
            text: "Sofríe la cebolla".into(),
            locale: "ca".into(),
        };
        let json = serde_json::to_string(&request);
        assert!(json.is_ok());
        let Ok(json) = json else { return };
        assert_eq!(
            serde_json::from_str::<TtsRequest>(&json).ok(),
            Some(request)
        );
    }

    #[test]
    fn speech_round_trips_with_integers_only() {
        let speech = TtsSpeech {
            audio_base64: "QUJD".into(),
            mime_type: "audio/mpeg".into(),
            duration_s: Seconds::new(12),
        };
        let json = serde_json::to_string(&speech);
        assert!(json.is_ok());
        let Ok(json) = json else { return };
        // No floats on the wire (RS-04): every number is an integer literal.
        assert!(!json.contains('.'), "{json}");
        assert!(json.contains("\"duration_s\":12"), "{json}");
        assert_eq!(serde_json::from_str::<TtsSpeech>(&json).ok(), Some(speech));
    }

    #[test]
    fn only_allowlisted_mime_types_are_playable() {
        let with = |mime_type: &str| TtsSpeech {
            audio_base64: "QUJD".into(),
            mime_type: mime_type.into(),
            duration_s: Seconds::new(1),
        };
        for allowed in TtsSpeech::MIME_TYPES {
            assert!(with(allowed).mime_type_allowed(), "{allowed}");
        }
        assert!(!with("text/html").mime_type_allowed());
        assert!(!with("").mime_type_allowed());
    }
}
