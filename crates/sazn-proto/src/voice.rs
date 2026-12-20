//! Client-safe voice DTOs: the ephemeral Live API credential.
//!
//! Cook Mode voice has two halves (DESIGN A.5.2): local grammar commands that
//! run offline, and conversational voice that runs on the server (RS-19). The
//! server holds the provider key; the client only ever receives the short-lived
//! token described here. Nothing in this module can open a session by itself.

use alloc::string::String;

use serde::{Deserialize, Serialize};

/// Request to open a conversational voice session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceSessionRequest {
    /// UI locale code (`es`, `ca`, `en`). The server validates the allowlist.
    pub locale: String,
}

/// Short-lived credential the client uses to open a provider Live API session.
///
/// Minted by the server from its long-lived provider key, scoped to one model
/// and to a short expiry. Handing it to the client is safe by design; the key
/// it was minted from never travels. It must never be logged nor persisted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveVoiceToken {
    /// Opaque ephemeral token.
    pub token: String,
    /// Unix seconds after which a session cannot be started.
    pub expires_at_epoch_s: i64,
    /// Model the credential is scoped to.
    pub model: String,
}

impl LiveVoiceToken {
    /// Whether the token is past its start-by deadline at `now_epoch_s`.
    #[must_use]
    pub const fn is_expired(&self, now_epoch_s: i64) -> bool {
        now_epoch_s >= self.expires_at_epoch_s
    }
}

#[cfg(test)]
mod tests {
    use super::{LiveVoiceToken, VoiceSessionRequest};

    #[test]
    fn a_token_round_trips_through_json_with_integers_only() {
        let token = LiveVoiceToken {
            token: "eph-123".into(),
            expires_at_epoch_s: 1_700_000_120,
            model: "sazn-live-1".into(),
        };
        let json = serde_json::to_string(&token);
        assert!(json.is_ok());
        let Ok(json) = json else { return };
        // No floats on the wire (RS-04): every number is an integer literal.
        assert!(!json.contains('.'), "{json}");
        assert_eq!(
            serde_json::from_str::<LiveVoiceToken>(&json).ok(),
            Some(token)
        );
    }

    #[test]
    fn expiry_is_inclusive_at_the_deadline() {
        let token = LiveVoiceToken {
            token: "eph-123".into(),
            expires_at_epoch_s: 100,
            model: "sazn-live-1".into(),
        };
        assert!(!token.is_expired(99));
        assert!(token.is_expired(100));
        assert!(token.is_expired(101));
    }

    #[test]
    fn the_request_carries_the_locale_code() {
        let request = VoiceSessionRequest {
            locale: "ca".into(),
        };
        assert_eq!(
            serde_json::from_str::<VoiceSessionRequest>(r#"{"locale":"ca"}"#).ok(),
            Some(request)
        );
    }
}
