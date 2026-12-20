//! Client half of the conversational voice session (DESIGN A.5.2, R14-R20).
//!
//! Two halves of voice, split by the architecture: the local grammar in
//! [`crate::cook::voice`] runs with no network, and the conversational half
//! needs a short-lived Live API credential minted by the server
//! (`POST /api/voice/live-token`, `sazn-server::voice`).
//!
//! This module implements the half the repository's contract documents:
//!
//! - [`LiveVoiceSession`]: the state machine that requests a token, accepts or
//!   rejects the answer, expires it at its deadline and stops.
//! - [`LiveTokenClient`]: the token request transport, with
//!   [`FakeLiveTokenClient`] for tests.
//!
//! What could not be verified: the provider's Live API socket protocol (the
//! WebSocket URL, the audio framing and the message schema) is not documented
//! anywhere in this repository, and the live service is not reachable from the
//! test environment. No socket transport is implemented rather than inventing
//! one; a future transport plugs in behind [`LiveTokenClient`] and the state
//! machine without changing either. The HTTP transport of [`LiveTokenClient`]
//! is also not implemented here (no wasm HTTP client in the workspace): the
//! fake stands in for it in tests, and the browser wiring provides it later.
//!
//! The token is a secret: it is consumed by [`LiveVoiceSession::token_received`]
//! and never stored in observable state, never logged and never rendered.

use std::collections::VecDeque;
use std::fmt;
use std::sync::Mutex;

use leptos::prelude::{Callable, Callback};
use sazn_proto::{LiveVoiceToken, VoiceSessionRequest};

use crate::i18n::Locale;

/// State of one conversational voice session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LiveVoiceState {
    /// No session; the local grammar still works.
    #[default]
    Closed,
    /// The token request is in flight.
    RequestingToken,
    /// A usable token arrived; a socket could be opened until the deadline.
    ///
    /// Only the deadline is kept: the token itself was handed off and dropped.
    Ready {
        /// Unix seconds after which the session cannot start.
        expires_at_epoch_s: i64,
    },
    /// The cook stopped the session.
    Stopped,
    /// The session could not continue.
    Failed(LiveVoiceError),
}

impl LiveVoiceState {
    /// Stable ASCII code used in tests and future `data-` attributes.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::RequestingToken => "requesting",
            Self::Ready { .. } => "ready",
            Self::Stopped => "stopped",
            Self::Failed(_) => "failed",
        }
    }

    /// Whether a request is in flight or a session is ready.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        matches!(self, Self::RequestingToken | Self::Ready { .. })
    }
}

/// Why a live voice session could not continue.
///
/// Never carries the token or the provider's message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveVoiceError {
    /// The answer arrived after the token's start-by deadline.
    Expired,
    /// The token request failed (network, plan, rate limit).
    RequestFailed,
}

impl LiveVoiceError {
    /// Stable machine-readable code for tests and diagnostics.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Expired => "LIVE_VOICE_EXPIRED",
            Self::RequestFailed => "LIVE_VOICE_REQUEST_FAILED",
        }
    }
}

/// State machine of one live voice session.
///
/// Pure and transport-free: the caller sends [`Self::start`]'s request,
/// applies the answer with [`Self::token_received`] or
/// [`Self::request_failed`], expires it with [`Self::tick`] and ends it with
/// [`Self::stop`]. Stale answers (after a stop or a newer start) are ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveVoiceSession {
    state: LiveVoiceState,
}

impl LiveVoiceSession {
    /// Closed session.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: LiveVoiceState::Closed,
        }
    }

    /// Current state.
    #[must_use]
    pub const fn state(&self) -> LiveVoiceState {
        self.state
    }

    /// Starts a session and returns the token request to send.
    ///
    /// Returns `None` when a session is already in flight or ready: one
    /// credential at a time, never two sockets' worth.
    pub fn start(&mut self, locale: Locale) -> Option<VoiceSessionRequest> {
        if self.state.is_active() {
            return None;
        }
        self.state = LiveVoiceState::RequestingToken;
        Some(VoiceSessionRequest {
            locale: locale.code().to_owned(),
        })
    }

    /// Applies a server answer received at `now_epoch_s`.
    ///
    /// The token is consumed here: only its deadline survives. An expired
    /// token fails the session instead of opening it.
    pub fn token_received(&mut self, token: LiveVoiceToken, now_epoch_s: i64) {
        if self.state != LiveVoiceState::RequestingToken {
            return; // stale answer after a stop or a restart
        }
        if token.is_expired(now_epoch_s) {
            self.state = LiveVoiceState::Failed(LiveVoiceError::Expired);
            return;
        }
        self.state = LiveVoiceState::Ready {
            expires_at_epoch_s: token.expires_at_epoch_s,
        };
    }

    /// Applies a failed token request.
    pub fn request_failed(&mut self, error: LiveVoiceError) {
        if self.state == LiveVoiceState::RequestingToken {
            self.state = LiveVoiceState::Failed(error);
        }
    }

    /// Stops the session. The local grammar keeps working.
    pub fn stop(&mut self) {
        self.state = LiveVoiceState::Stopped;
    }

    /// Expires a ready session at its deadline.
    pub fn tick(&mut self, now_epoch_s: i64) {
        if let LiveVoiceState::Ready { expires_at_epoch_s } = self.state {
            if now_epoch_s >= expires_at_epoch_s {
                self.state = LiveVoiceState::Failed(LiveVoiceError::Expired);
            }
        }
    }
}

/// Answer of the token endpoint.
#[derive(Clone, PartialEq, Eq)]
pub enum TokenOutcome {
    /// A minted credential.
    Token(LiveVoiceToken),
    /// The request failed.
    Failed(LiveVoiceError),
}

impl fmt::Debug for TokenOutcome {
    /// Redacts the credential: it must never reach a log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Token(_) => f.write_str("Token(<redacted>)"),
            Self::Failed(error) => f.debug_tuple("Failed").field(error).finish(),
        }
    }
}

/// Receives the answer of a token request once it is ready.
pub type TokenCallback = Callback<TokenOutcome>;

/// Requests one Live API token from the server.
///
/// Implementations must be shareable across tasks. `done` may run after
/// [`Self::request`] returns; the fake answers inline.
pub trait LiveTokenClient: Send + Sync {
    /// Sends `request` (`POST /api/voice/live-token`).
    fn request(&self, request: VoiceSessionRequest, done: TokenCallback);
}

/// Deterministic [`LiveTokenClient`] for tests: pops scripted answers in
/// order and records every request it received.
#[derive(Default)]
pub struct FakeLiveTokenClient {
    replies: Mutex<VecDeque<TokenOutcome>>,
    requests: Mutex<Vec<VoiceSessionRequest>>,
}

impl FakeLiveTokenClient {
    /// Builds a fake that will answer with `replies` in order.
    #[must_use]
    pub fn new(replies: Vec<TokenOutcome>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            requests: Mutex::new(Vec::new()),
        }
    }

    /// Every request received so far, in order.
    #[must_use]
    pub fn requested(&self) -> Vec<VoiceSessionRequest> {
        let requests = self
            .requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        requests.clone()
    }

    /// How many scripted answers are left.
    #[must_use]
    pub fn remaining(&self) -> usize {
        let replies = self
            .replies
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        replies.len()
    }
}

impl fmt::Debug for FakeLiveTokenClient {
    /// Prints counts only: the scripted answers hold credentials.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeLiveTokenClient")
            .field("remaining", &self.remaining())
            .field("requests", &self.requested().len())
            .finish()
    }
}

impl LiveTokenClient for FakeLiveTokenClient {
    fn request(&self, request: VoiceSessionRequest, done: TokenCallback) {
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
            Some(outcome) => done.run(outcome),
            // An exhausted script is a test bug, not a silent success.
            None => done.run(TokenOutcome::Failed(LiveVoiceError::RequestFailed)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use leptos::prelude::{Callback, Owner};
    use sazn_proto::{LiveVoiceToken, VoiceSessionRequest};

    use super::{
        FakeLiveTokenClient, LiveTokenClient, LiveVoiceError, LiveVoiceSession, LiveVoiceState,
        TokenOutcome,
    };
    use crate::i18n::Locale;

    fn token(expires_at_epoch_s: i64) -> LiveVoiceToken {
        LiveVoiceToken {
            token: "eph-secret-123".to_owned(),
            expires_at_epoch_s,
            model: "sazn-live-1".to_owned(),
        }
    }

    #[test]
    fn a_session_walks_from_closed_to_ready() {
        let mut session = LiveVoiceSession::new();
        assert_eq!(session.state(), LiveVoiceState::Closed);
        let request = session.start(Locale::Es);
        assert_eq!(session.state(), LiveVoiceState::RequestingToken);
        assert_eq!(session.state().code(), "requesting");
        // One credential at a time.
        assert_eq!(session.start(Locale::Ca), None);
        let Some(request) = request else {
            return;
        };
        assert_eq!(request.locale, "es");
        session.token_received(token(1_700_000_120), 1_700_000_000);
        assert_eq!(
            session.state(),
            LiveVoiceState::Ready {
                expires_at_epoch_s: 1_700_000_120
            }
        );
        assert!(session.state().is_active());
    }

    #[test]
    fn an_expired_token_fails_instead_of_opening() {
        let mut session = LiveVoiceSession::new();
        let _ = session.start(Locale::Es);
        session.token_received(token(100), 100);
        assert_eq!(
            session.state(),
            LiveVoiceState::Failed(LiveVoiceError::Expired)
        );
        // The local grammar keeps working: the error is not "active".
        assert!(!session.state().is_active());
    }

    #[test]
    fn a_ready_session_expires_at_its_deadline() {
        let mut session = LiveVoiceSession::new();
        let _ = session.start(Locale::Es);
        session.token_received(token(100), 50);
        session.tick(99);
        assert!(matches!(session.state(), LiveVoiceState::Ready { .. }));
        session.tick(100);
        assert_eq!(
            session.state(),
            LiveVoiceState::Failed(LiveVoiceError::Expired)
        );
    }

    #[test]
    fn stale_answers_after_a_stop_are_ignored() {
        let mut session = LiveVoiceSession::new();
        let _ = session.start(Locale::Es);
        session.stop();
        assert_eq!(session.state(), LiveVoiceState::Stopped);
        session.token_received(token(1_700_000_120), 1_700_000_000);
        assert_eq!(session.state(), LiveVoiceState::Stopped);
        session.request_failed(LiveVoiceError::RequestFailed);
        assert_eq!(session.state(), LiveVoiceState::Stopped);
        // A new session can start after a stop.
        assert!(session.start(Locale::Ca).is_some());
        assert_eq!(session.state(), LiveVoiceState::RequestingToken);
    }

    #[test]
    fn a_failed_request_is_reported() {
        let mut session = LiveVoiceSession::new();
        let _ = session.start(Locale::En);
        session.request_failed(LiveVoiceError::RequestFailed);
        assert_eq!(
            session.state(),
            LiveVoiceState::Failed(LiveVoiceError::RequestFailed)
        );
        assert_eq!(session.state().code(), "failed");
    }

    #[test]
    fn the_token_request_shape_matches_the_server_contract() {
        Owner::new().with(|| {
            let mut session = LiveVoiceSession::new();
            let Some(request) = session.start(Locale::Ca) else {
                return;
            };
            let client = FakeLiveTokenClient::new(vec![TokenOutcome::Token(token(1_700_000_120))]);
            let received = Arc::new(Mutex::new(Vec::new()));
            let answer = Arc::clone(&received);
            let done = Callback::new(move |outcome: TokenOutcome| {
                let mut received = answer
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                received.push(outcome);
            });
            client.request(request, done);
            let requests = client.requested();
            assert_eq!(requests.len(), 1);
            let Some(sent) = requests.first() else {
                return;
            };
            // The server validates this allowlist and reads nothing else.
            assert_eq!(sent.locale, "ca");
            assert_eq!(
                serde_json::to_string(sent).unwrap_or_default(),
                r#"{"locale":"ca"}"#
            );
            assert_eq!(client.remaining(), 0);
            let received = received
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(received.len(), 1);
            let Some(TokenOutcome::Token(answer)) = received.first() else {
                return;
            };
            session.token_received(answer.clone(), 1_700_000_000);
            assert!(matches!(session.state(), LiveVoiceState::Ready { .. }));
        });
    }

    #[test]
    fn an_exhausted_script_fails_loudly() {
        Owner::new().with(|| {
            let client = FakeLiveTokenClient::new(Vec::new());
            let received = Arc::new(Mutex::new(None));
            let answer = Arc::clone(&received);
            let done = Callback::new(move |outcome: TokenOutcome| {
                let mut received = answer
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                *received = Some(outcome);
            });
            client.request(
                VoiceSessionRequest {
                    locale: "es".into(),
                },
                done,
            );
            let received = received
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(
                *received,
                Some(TokenOutcome::Failed(LiveVoiceError::RequestFailed))
            );
        });
    }

    #[test]
    fn debug_never_prints_the_credential() {
        let outcome = TokenOutcome::Token(token(1_700_000_120));
        assert_eq!(format!("{outcome:?}"), "Token(<redacted>)");
        assert!(!format!("{outcome:?}").contains("eph-secret-123"));
        let client = FakeLiveTokenClient::new(vec![TokenOutcome::Token(token(1))]);
        assert!(!format!("{client:?}").contains("eph-secret-123"));

        // Once applied, the state keeps only the deadline.
        let mut session = LiveVoiceSession::new();
        let _ = session.start(Locale::Es);
        session.token_received(token(1_700_000_120), 1_700_000_000);
        let rendered = format!("{:?}", session.state());
        assert!(!rendered.contains("eph-secret-123"));
        assert!(rendered.contains("1700000120"));
    }

    #[test]
    fn errors_have_distinct_stable_codes() {
        let all = [LiveVoiceError::Expired, LiveVoiceError::RequestFailed];
        let mut codes: Vec<&str> = all.iter().map(|error| error.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
        assert!(codes.iter().all(|code| code.starts_with("LIVE_VOICE_")));
    }
}
