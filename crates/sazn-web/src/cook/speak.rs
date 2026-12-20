//! Reading Cook Mode steps aloud (BLUEPRINT §7.1, R15/R17).
//!
//! The device's own speech synthesizer reads the step: no network, no key and
//! no audio leaving the device. When a server session exists, the metered TTS
//! endpoint (`sazn-server::tts`, `POST /api/tts/speech`) can read it instead:
//! the server holds the provider key and the client only receives the audio.
//!
//! Both voices sit behind [`SpeechClient`] and [`speak_step`]: tests use
//! [`FakeSpeechClient`], and no path logs the session token, the spoken text
//! or the audio.
//!
//! The HTTP transport of [`SpeechClient`] (`POST /api/tts/speech`) is not
//! implemented in this crate: the workspace has no wasm HTTP client, so the
//! trait is the seam a hydrate transport plugs into, and the fake is the only
//! implementation shipped here.
//!
//! The control never auto-speaks and never touches the timer bar: it is a
//! user-initiated toggle whose status is a polite live region, while the timer
//! bar keeps its assertive one (RS-26). A browser without a synthesizer gets
//! the [`SpeakState::Unsupported`] fallback and the step stays on screen.

use std::collections::VecDeque;
use std::fmt;
use std::sync::Mutex;

use leptos::prelude::{Callable, Callback};
use sazn_proto::{TtsRequest, TtsSpeech};

use crate::i18n::Locale;

/// State of the speak control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeakState {
    /// Not speaking; the control is ready.
    #[default]
    Idle,
    /// The step is being read aloud.
    Speaking,
    /// No voice is available here.
    Unsupported,
}

impl SpeakState {
    /// Stable ASCII code used in `data-speak-state` and tests.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Speaking => "speaking",
            Self::Unsupported => "unsupported",
        }
    }

    /// i18n key of the toggle label.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Speaking => "speak.stop",
            Self::Idle | Self::Unsupported => "speak.read",
        }
    }

    /// i18n key of the polite status message, `None` when there is nothing
    /// worth announcing.
    #[must_use]
    pub const fn status_key(self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Speaking => Some("speak.speaking"),
            Self::Unsupported => Some("speak.unsupported"),
        }
    }
}

/// Speaks `text` in `locale`, replacing any previous utterance.
///
/// Returns whether synthesis started. Outside the browser (server render,
/// tests) it returns `false`: the control then shows its fallback note.
pub fn speak(locale: Locale, text: &str) -> bool {
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    {
        imp::speak(locale, text)
    }
    #[cfg(not(all(target_arch = "wasm32", feature = "hydrate")))]
    {
        let _ = (locale, text);
        false
    }
}

/// Stops any speech if it is running. No-op outside the browser.
pub fn stop_speaking() {
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    imp::stop();
}

/// Why a server speech request did not produce audio.
///
/// Never carries the token, the spoken text or the provider's message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeechError {
    /// No session, or the token was rejected.
    Unauthenticated,
    /// The plan or the household cannot use voice right now.
    Forbidden,
    /// Too many requests; retry later.
    RateLimited,
    /// The speech service or the network is unavailable.
    Unavailable,
    /// The server answered with something unusable.
    InvalidResponse,
}

impl SpeechError {
    /// Stable machine-readable code for tests and diagnostics.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Unauthenticated => "SPEECH_UNAUTHENTICATED",
            Self::Forbidden => "SPEECH_FORBIDDEN",
            Self::RateLimited => "SPEECH_RATE_LIMITED",
            Self::Unavailable => "SPEECH_UNAVAILABLE",
            Self::InvalidResponse => "SPEECH_INVALID_RESPONSE",
        }
    }
}

/// Answer of one server speech request.
#[derive(Clone, PartialEq, Eq)]
pub enum SpeechOutcome {
    /// Synthesized audio, ready to play.
    Audio(TtsSpeech),
    /// No audio; the device synthesizer is the fallback.
    Failed(SpeechError),
}

impl fmt::Debug for SpeechOutcome {
    /// Redacts the audio: the payload is never logged, only played.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Audio(_) => f.write_str("Audio(<redacted>)"),
            Self::Failed(error) => f.debug_tuple("Failed").field(error).finish(),
        }
    }
}

/// Receives the answer of a speech request once it is ready.
pub type SpeechCallback = Callback<SpeechOutcome>;

/// Transport of the server speech endpoint.
///
/// Implementations must be shareable across tasks. `done` may run after
/// [`Self::synthesize`] returns (the HTTP client is asynchronous); the fake
/// answers inline.
pub trait SpeechClient: Send + Sync {
    /// Requests speech for `request`.
    fn synthesize(&self, request: TtsRequest, done: SpeechCallback);
}

/// Which voice answered a speak request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeakRoute {
    /// The server speech client took the request.
    Server,
    /// The device synthesizer started.
    Device,
    /// No voice is available here.
    Unsupported,
}

/// Reads `text` with the best available voice and returns which one was used.
///
/// A signed-in session with a server speech client prefers the server; the
/// device synthesizer is the fallback and the only voice when signed out. An
/// empty step never reaches the server, and `on_server_speech` runs only when
/// the server path was taken (possibly after this call returns).
pub fn speak_step(
    locale: Locale,
    text: &str,
    signed_in: bool,
    client: Option<&dyn SpeechClient>,
    on_server_speech: SpeechCallback,
) -> SpeakRoute {
    let trimmed = text.trim();
    if signed_in && !trimmed.is_empty() {
        if let Some(client) = client {
            client.synthesize(
                TtsRequest {
                    text: trimmed.to_owned(),
                    locale: locale.code().to_owned(),
                },
                on_server_speech,
            );
            return SpeakRoute::Server;
        }
    }
    if speak(locale, trimmed) {
        SpeakRoute::Device
    } else {
        SpeakRoute::Unsupported
    }
}

/// Plays synthesized speech through the device's audio output.
///
/// Returns whether playback started. Outside the browser (server render,
/// tests) it returns `false`: there is no audio output to play into.
pub fn play_speech(speech: &TtsSpeech) -> bool {
    if !speech.mime_type_allowed() {
        return false;
    }
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    {
        imp::play(speech)
    }
    #[cfg(not(all(target_arch = "wasm32", feature = "hydrate")))]
    {
        false
    }
}

/// Deterministic [`SpeechClient`] for tests: pops scripted answers in order
/// and records every request it received.
#[derive(Default)]
pub struct FakeSpeechClient {
    replies: Mutex<VecDeque<SpeechOutcome>>,
    requests: Mutex<Vec<TtsRequest>>,
}

impl FakeSpeechClient {
    /// Builds a fake that will answer with `replies` in order.
    #[must_use]
    pub fn new(replies: Vec<SpeechOutcome>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            requests: Mutex::new(Vec::new()),
        }
    }

    /// Every request received so far, in order.
    #[must_use]
    pub fn requested(&self) -> Vec<TtsRequest> {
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

impl fmt::Debug for FakeSpeechClient {
    /// Prints counts only: the scripted answers hold audio.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeSpeechClient")
            .field("remaining", &self.remaining())
            .field("requests", &self.requested().len())
            .finish()
    }
}

impl SpeechClient for FakeSpeechClient {
    fn synthesize(&self, request: TtsRequest, done: SpeechCallback) {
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
            None => done.run(SpeechOutcome::Failed(SpeechError::Unavailable)),
        }
    }
}

/// Browser implementation: the `SpeechSynthesis` API and an audio element.
///
/// Everything goes through `js_sys::Reflect` so no `web-sys` binding is
/// needed, matching the voice and wake-lock glue. Synthesis runs on the
/// device: the text never reaches SAZN's servers.
#[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
mod imp {
    use std::cell::RefCell;

    use js_sys::Reflect;
    use sazn_proto::TtsSpeech;
    use wasm_bindgen::{JsCast, JsValue};

    use crate::i18n::Locale;

    thread_local! {
        /// Audio element of the last server utterance, while it plays.
        static AUDIO: RefCell<Option<JsValue>> = const { RefCell::new(None) };
    }

    /// BCP 47 tag handed to the synthesizer.
    const fn language_tag(locale: Locale) -> &'static str {
        match locale {
            Locale::Es => "es-ES",
            Locale::Ca => "ca-ES",
            Locale::En => "en-US",
        }
    }

    pub fn speak(locale: Locale, text: &str) -> bool {
        stop();
        let Some(synthesis) = synthesis() else {
            return false;
        };
        let Some(utterance) = utterance(text, language_tag(locale)) else {
            return false;
        };
        reflect_fn(&synthesis, "speak")
            .is_some_and(|speak| speak.call1(&synthesis, &utterance).is_ok())
    }

    pub fn play(speech: &TtsSpeech) -> bool {
        stop();
        let global = js_sys::global();
        let Some(constructor) = Reflect::get(&global, &key("Audio"))
            .ok()
            .and_then(|value| value.dyn_into::<js_sys::Function>().ok())
        else {
            return false;
        };
        let source = format!("data:{};base64,{}", speech.mime_type, speech.audio_base64);
        let Ok(audio) = Reflect::construct(
            &constructor,
            &js_sys::Array::of1(&JsValue::from_str(&source)),
        ) else {
            return false;
        };
        let started = reflect_fn(&audio, "play").is_some_and(|play| play.call0(&audio).is_ok());
        if started {
            AUDIO.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    *slot = Some(audio);
                }
            });
        }
        started
    }

    pub fn stop() {
        if let Some(synthesis) = synthesis() {
            if let Some(cancel) = reflect_fn(&synthesis, "cancel") {
                let _ = cancel.call0(&synthesis);
            }
        }
        AUDIO.with(|slot| {
            if let Ok(mut slot) = slot.try_borrow_mut() {
                if let Some(audio) = slot.take() {
                    if let Some(pause) = reflect_fn(&audio, "pause") {
                        let _ = pause.call0(&audio);
                    }
                }
            }
        });
    }

    /// The browser's speech synthesizer, when it has one.
    fn synthesis() -> Option<JsValue> {
        Reflect::get(&js_sys::global(), &key("speechSynthesis"))
            .ok()
            .filter(|value| !value.is_undefined() && !value.is_null())
    }

    /// One utterance carrying the text and the language.
    fn utterance(text: &str, tag: &str) -> Option<JsValue> {
        let ctor = Reflect::get(&js_sys::global(), &key("SpeechSynthesisUtterance"))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        let utterance =
            Reflect::construct(&ctor, &js_sys::Array::of1(&JsValue::from_str(text))).ok()?;
        Reflect::set(&utterance, &key("lang"), &JsValue::from_str(tag)).ok()?;
        Some(utterance)
    }

    fn reflect_fn(target: &JsValue, name: &str) -> Option<js_sys::Function> {
        Reflect::get(target, &key(name))
            .ok()
            .and_then(|function| function.dyn_into::<js_sys::Function>().ok())
    }

    fn key(name: &str) -> JsValue {
        JsValue::from_str(name)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use leptos::prelude::{Callback, Owner};
    use sazn_core::num::Seconds;
    use sazn_proto::{TtsRequest, TtsSpeech};

    use super::{
        play_speech, speak, speak_step, stop_speaking, FakeSpeechClient, SpeakRoute, SpeakState,
        SpeechClient, SpeechError, SpeechOutcome,
    };
    use crate::i18n::Locale;

    fn speech() -> TtsSpeech {
        TtsSpeech {
            audio_base64: "QUJD".to_owned(),
            mime_type: "audio/mpeg".to_owned(),
            duration_s: Seconds::new(2),
        }
    }

    #[test]
    fn states_have_stable_codes_and_keys() {
        assert_eq!(SpeakState::default(), SpeakState::Idle);
        assert_eq!(SpeakState::Idle.code(), "idle");
        assert_eq!(SpeakState::Speaking.code(), "speaking");
        assert_eq!(SpeakState::Unsupported.code(), "unsupported");
        assert_eq!(SpeakState::Idle.label_key(), "speak.read");
        assert_eq!(SpeakState::Speaking.label_key(), "speak.stop");
        assert_eq!(SpeakState::Unsupported.label_key(), "speak.read");
        assert_eq!(SpeakState::Idle.status_key(), None);
        assert_eq!(SpeakState::Speaking.status_key(), Some("speak.speaking"));
        assert_eq!(
            SpeakState::Unsupported.status_key(),
            Some("speak.unsupported")
        );
    }

    #[test]
    fn outside_the_browser_speaking_falls_back_quietly() {
        // The SSR/test build has no synthesizer: the call reports failure so
        // the control can show its fallback, and stopping is a no-op.
        for locale in Locale::ALL {
            assert!(!speak(locale, "Sofríe la cebolla"));
        }
        stop_speaking();
        assert!(!play_speech(&speech()));
    }

    #[test]
    fn a_signed_in_session_speaks_through_the_server() {
        Owner::new().with(|| {
            let client = FakeSpeechClient::new(vec![SpeechOutcome::Audio(speech())]);
            let heard = Arc::new(Mutex::new(Vec::new()));
            let received = Arc::clone(&heard);
            let done = Callback::new(move |outcome: SpeechOutcome| {
                let mut heard = received
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                heard.push(outcome);
            });
            let route = speak_step(
                Locale::Ca,
                "  Sofríe la cebolla  ",
                true,
                Some(&client),
                done,
            );
            assert_eq!(route, SpeakRoute::Server);
            let requests = client.requested();
            assert_eq!(requests.len(), 1);
            let Some(request) = requests.first() else {
                return;
            };
            assert_eq!(request.text, "Sofríe la cebolla");
            assert_eq!(request.locale, "ca");
            assert_eq!(client.remaining(), 0);
            let heard = heard
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(heard.len(), 1);
        });
    }

    #[test]
    fn signed_out_never_reaches_the_server() {
        Owner::new().with(|| {
            let client = FakeSpeechClient::new(vec![SpeechOutcome::Audio(speech())]);
            let route = speak_step(
                Locale::Es,
                "Sofríe la cebolla",
                false,
                Some(&client),
                Callback::new(|_| {}),
            );
            // No device synthesizer outside the browser: the honest answer is
            // "unsupported", never a fake success.
            assert_eq!(route, SpeakRoute::Unsupported);
            assert_eq!(client.requested().len(), 0);
            assert_eq!(client.remaining(), 1);
        });
    }

    #[test]
    fn a_signed_in_session_without_a_client_falls_back_to_the_device() {
        Owner::new().with(|| {
            let route = speak_step(
                Locale::En,
                "Stir the onion",
                true,
                None,
                Callback::new(|_| {}),
            );
            assert_eq!(route, SpeakRoute::Unsupported);
        });
    }

    #[test]
    fn an_empty_step_never_reaches_the_server() {
        Owner::new().with(|| {
            let client = FakeSpeechClient::new(vec![SpeechOutcome::Audio(speech())]);
            for text in ["", "   "] {
                let route =
                    speak_step(Locale::Es, text, true, Some(&client), Callback::new(|_| {}));
                assert_eq!(route, SpeakRoute::Unsupported, "{text:?}");
            }
            assert_eq!(client.requested().len(), 0);
        });
    }

    #[test]
    fn a_server_failure_is_delivered_not_hidden() {
        Owner::new().with(|| {
            let client =
                FakeSpeechClient::new(vec![SpeechOutcome::Failed(SpeechError::RateLimited)]);
            let outcome = Arc::new(Mutex::new(None));
            let received = Arc::clone(&outcome);
            let done = Callback::new(move |answer: SpeechOutcome| {
                let mut outcome = received
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                *outcome = Some(answer);
            });
            assert_eq!(
                speak_step(Locale::Es, "Cuece", true, Some(&client), done),
                SpeakRoute::Server
            );
            let outcome = outcome
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(
                *outcome,
                Some(SpeechOutcome::Failed(SpeechError::RateLimited))
            );
        });
    }

    #[test]
    fn an_exhausted_script_fails_loudly() {
        Owner::new().with(|| {
            let client = FakeSpeechClient::new(Vec::new());
            let outcome = Arc::new(Mutex::new(None));
            let received = Arc::clone(&outcome);
            let done = Callback::new(move |answer: SpeechOutcome| {
                let mut outcome = received
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                *outcome = Some(answer);
            });
            client.synthesize(
                TtsRequest {
                    text: "Hola".to_owned(),
                    locale: "es".to_owned(),
                },
                done,
            );
            let outcome = outcome
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(
                *outcome,
                Some(SpeechOutcome::Failed(SpeechError::Unavailable))
            );
        });
    }

    #[test]
    fn errors_have_distinct_stable_codes() {
        let all = [
            SpeechError::Unauthenticated,
            SpeechError::Forbidden,
            SpeechError::RateLimited,
            SpeechError::Unavailable,
            SpeechError::InvalidResponse,
        ];
        let mut codes: Vec<&str> = all.iter().map(|error| error.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
        assert!(codes.iter().all(|code| code.starts_with("SPEECH_")));
    }

    #[test]
    fn debug_never_prints_the_audio() {
        let rendered = format!("{:?}", SpeechOutcome::Audio(speech()));
        assert_eq!(rendered, "Audio(<redacted>)");
        assert!(!rendered.contains("QUJD"));
        let client = FakeSpeechClient::new(vec![SpeechOutcome::Audio(speech())]);
        assert!(!format!("{client:?}").contains("QUJD"));
    }
}
