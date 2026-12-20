//! Hands-free voice commands in Cook Mode (DESIGN A.5.2).
//!
//! Two halves, split by the architecture:
//!
//! - Local grammar: an accent-insensitive keyword table in es/ca/en parsed
//!   with no network. Unambiguous commands run immediately (RS-08: Cook Mode
//!   never waits for anything).
//! - Conversational voice: goes to the server, which mints a short-lived Live
//!   API token (`sazn-server::voice`). This crate never holds a provider key.
//!
//! The floating bar has three states: [`VoiceBarState::Idle`],
//! [`VoiceBarState::Listening`] and [`VoiceBarState::Muted`]. When the
//! microphone is muted or the browser has no speech recognition, one-tap quick
//! actions keep every command reachable: the bar never blocks the cook.

use leptos::prelude::Callback;
use sazn_core::normalize::normalize;

use crate::cook::session::CookSession;
use crate::cook::timer::TimerState;
use crate::i18n::Locale;

/// One command the cook can speak (or tap).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VoiceCommand {
    /// Advance to the next step.
    Next,
    /// Go back to the previous step.
    Previous,
    /// Start or pause the timer of the current step.
    ToggleTimer,
    /// Reset the timer of the current step.
    ResetTimer,
    /// Ask for the current step again.
    Repeat,
    /// Stop listening and mute the voice.
    Stop,
}

impl VoiceCommand {
    /// Every command, in display order.
    pub const ALL: [Self; 6] = [
        Self::Next,
        Self::Previous,
        Self::ToggleTimer,
        Self::ResetTimer,
        Self::Repeat,
        Self::Stop,
    ];

    /// Stable ASCII code used in tests and logs.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Next => "next",
            Self::Previous => "previous",
            Self::ToggleTimer => "toggle_timer",
            Self::ResetTimer => "reset_timer",
            Self::Repeat => "repeat",
            Self::Stop => "stop",
        }
    }
}

/// State of the floating voice bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VoiceBarState {
    /// Microphone off; the bar is ready to listen.
    #[default]
    Idle,
    /// Speech recognition is running.
    Listening,
    /// Voice paused or unavailable; quick actions stay reachable.
    Muted,
}

impl VoiceBarState {
    /// Stable ASCII code used in `data-voice-state` and tests.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Listening => "listening",
            Self::Muted => "muted",
        }
    }

    /// i18n key of the short state label.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Idle => "voice.idle",
            Self::Listening => "voice.listening",
            Self::Muted => "voice.muted",
        }
    }
}

/// Why speech recognition ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceEnd {
    /// The recognizer stopped on its own or after a command.
    Stopped,
    /// The recognizer failed (no permission, no microphone, network-free error).
    Error,
}

/// What a command did, shown as a polite confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceFeedback {
    /// Moved to the next step.
    Next,
    /// Moved to the previous step.
    Previous,
    /// The current step timer is now running.
    TimerStarted,
    /// The current step timer is now paused.
    TimerPaused,
    /// The current step timer went back to its full duration.
    TimerReset,
    /// The current step has no timer to control.
    NoTimer,
    /// The step did not move: already at the edge.
    Boundary,
    /// The step was asked for again.
    Repeat,
    /// Voice was paused.
    Stopped,
}

impl VoiceFeedback {
    /// i18n key of the confirmation message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Next => "voice.feedback.next",
            Self::Previous => "voice.feedback.previous",
            Self::TimerStarted => "voice.feedback.timer_started",
            Self::TimerPaused => "voice.feedback.timer_paused",
            Self::TimerReset => "voice.feedback.timer_reset",
            Self::NoTimer => "voice.feedback.no_timer",
            Self::Boundary => "voice.feedback.boundary",
            Self::Repeat => "voice.feedback.repeat",
            Self::Stopped => "voice.feedback.stopped",
        }
    }
}

/// Local grammar: normalized phrases, most specific first.
///
/// Both the phrase and the transcript go through [`normalize`], so case,
/// accents and the Catalan middle dot never matter. A phrase only matches on
/// whole words, never inside another one. Reset phrases must precede the bare
/// timer words or "reset timer" would only toggle.
const PHRASES: &[(&str, VoiceCommand)] = &[
    ("reiniciar temporizador", VoiceCommand::ResetTimer),
    ("reinicia el temporizador", VoiceCommand::ResetTimer),
    ("reinicia temporizador", VoiceCommand::ResetTimer),
    ("reiniciar temporitzador", VoiceCommand::ResetTimer),
    ("reinicia el temporitzador", VoiceCommand::ResetTimer),
    ("reset timer", VoiceCommand::ResetTimer),
    ("restart timer", VoiceCommand::ResetTimer),
    ("paso siguiente", VoiceCommand::Next),
    ("siguiente", VoiceCommand::Next),
    ("pas seguent", VoiceCommand::Next),
    ("seguent", VoiceCommand::Next),
    ("next step", VoiceCommand::Next),
    ("next", VoiceCommand::Next),
    ("paso anterior", VoiceCommand::Previous),
    ("pas anterior", VoiceCommand::Previous),
    ("anterior", VoiceCommand::Previous),
    ("atras", VoiceCommand::Previous),
    ("enrere", VoiceCommand::Previous),
    ("previous step", VoiceCommand::Previous),
    ("previous", VoiceCommand::Previous),
    ("go back", VoiceCommand::Previous),
    ("back", VoiceCommand::Previous),
    ("temporizador", VoiceCommand::ToggleTimer),
    ("temporitzador", VoiceCommand::ToggleTimer),
    ("timer", VoiceCommand::ToggleTimer),
    ("repetir", VoiceCommand::Repeat),
    ("repite", VoiceCommand::Repeat),
    ("repeteix", VoiceCommand::Repeat),
    ("repeat", VoiceCommand::Repeat),
    ("silencio", VoiceCommand::Stop),
    ("silenci", VoiceCommand::Stop),
    ("stop listening", VoiceCommand::Stop),
    ("mute", VoiceCommand::Stop),
];

/// Parses a spoken transcript into a command, accent- and case-insensitively.
///
/// Returns `None` when no unambiguous local command matches: that text is the
/// conversational half, which belongs to the server.
#[must_use]
pub fn parse_command(transcript: &str) -> Option<VoiceCommand> {
    let spoken = normalize(transcript);
    if spoken.is_empty() {
        return None;
    }
    PHRASES
        .iter()
        .find_map(|(phrase, command)| contains_phrase(&spoken, phrase).then_some(*command))
}

/// Whole-word containment of `needle` in `haystack`.
fn contains_phrase(haystack: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(offset) = haystack.get(start..).and_then(|rest| rest.find(needle)) {
        let begin = start.saturating_add(offset);
        let end = begin.saturating_add(needle.len());
        let before_ok = haystack
            .get(..begin)
            .and_then(|prefix| prefix.chars().next_back())
            .is_none_or(|character| !character.is_alphanumeric());
        let after_ok = haystack
            .get(end..)
            .and_then(|suffix| suffix.chars().next())
            .is_none_or(|character| !character.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = end;
    }
    false
}

/// Applies one command to the session and reports what happened.
pub fn apply_command(
    session: &mut CookSession,
    command: VoiceCommand,
    total_steps: usize,
    now_epoch_s: i64,
) -> VoiceFeedback {
    match command {
        VoiceCommand::Next => {
            let before = session.step;
            session.step_forward(total_steps);
            if session.step == before {
                VoiceFeedback::Boundary
            } else {
                VoiceFeedback::Next
            }
        }
        VoiceCommand::Previous => {
            let before = session.step;
            session.step_back();
            if session.step == before {
                VoiceFeedback::Boundary
            } else {
                VoiceFeedback::Previous
            }
        }
        VoiceCommand::ToggleTimer => match current_timer(session) {
            Some(id) => {
                session.toggle_timer(id, now_epoch_s);
                let running = session
                    .timers
                    .iter()
                    .any(|timer| timer.id == id && timer.state == TimerState::Running);
                if running {
                    VoiceFeedback::TimerStarted
                } else {
                    VoiceFeedback::TimerPaused
                }
            }
            None => VoiceFeedback::NoTimer,
        },
        VoiceCommand::ResetTimer => match current_timer(session) {
            Some(id) => {
                session.reset_timer(id);
                VoiceFeedback::TimerReset
            }
            None => VoiceFeedback::NoTimer,
        },
        VoiceCommand::Repeat => VoiceFeedback::Repeat,
        VoiceCommand::Stop => VoiceFeedback::Stopped,
    }
}

/// Id of the first timer that belongs to the current step.
fn current_timer(session: &CookSession) -> Option<u32> {
    session
        .timers
        .iter()
        .find(|timer| timer.step_index == session.step)
        .map(|timer| timer.id)
}

/// Starts browser speech recognition, feeding transcripts to `on_text`.
///
/// Returns whether recognition started. Outside the browser (server render,
/// tests) it returns `false`: the bar then falls back to quick actions.
pub fn start_recognition(
    locale: Locale,
    on_text: Callback<String>,
    on_end: Callback<VoiceEnd>,
) -> bool {
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    {
        imp::start(locale, on_text, on_end)
    }
    #[cfg(not(all(target_arch = "wasm32", feature = "hydrate")))]
    {
        let _ = (locale, on_text, on_end);
        false
    }
}

/// Stops speech recognition if it is running. No-op outside the browser.
pub fn stop_recognition() {
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    imp::stop();
}

/// Browser implementation: the `SpeechRecognition` API, webkit-prefixed
/// where needed.
///
/// Everything goes through `js_sys::Reflect` so no `web-sys` binding is
/// needed, matching the wake-lock glue. Recognition runs on the device: the
/// audio never reaches SAZN's servers, only the parsed command does.
#[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
mod imp {
    use std::cell::RefCell;

    use js_sys::Reflect;
    use leptos::prelude::{Callable, Callback};
    use wasm_bindgen::{closure::Closure, JsCast, JsValue};

    use super::VoiceEnd;
    use crate::i18n::Locale;

    /// One JS event handler kept alive while the recognizer exists.
    type Handler = Closure<dyn FnMut(JsValue)>;

    thread_local! {
        /// The live recognizer, while listening.
        static RECOGNIZER: RefCell<Option<JsValue>> = const { RefCell::new(None) };
        /// Event handlers kept alive while the recognizer exists. They are
        /// released on the next start or stop, never from inside a handler:
        /// dropping a running closure is not allowed.
        static HANDLERS: RefCell<Vec<Handler>> = const { RefCell::new(Vec::new()) };
    }

    /// BCP 47 tag handed to the recognizer.
    const fn language_tag(locale: Locale) -> &'static str {
        match locale {
            Locale::Es => "es-ES",
            Locale::Ca => "ca-ES",
            Locale::En => "en-US",
        }
    }

    pub fn start(locale: Locale, on_text: Callback<String>, on_end: Callback<VoiceEnd>) -> bool {
        stop();
        let Some(recognizer) = new_recognizer() else {
            return false;
        };
        if Reflect::set(
            &recognizer,
            &key("lang"),
            &JsValue::from_str(language_tag(locale)),
        )
        .is_err()
            || Reflect::set(&recognizer, &key("continuous"), &JsValue::TRUE).is_err()
            || Reflect::set(&recognizer, &key("interimResults"), &JsValue::FALSE).is_err()
        {
            return false;
        }
        let result_handler = Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
            if let Some(text) = final_transcript(&event) {
                on_text.run(text);
            }
        });
        let end_handler = Closure::<dyn FnMut(JsValue)>::new(move |_event: JsValue| {
            on_end.run(VoiceEnd::Stopped);
        });
        let error_handler = Closure::<dyn FnMut(JsValue)>::new(move |_event: JsValue| {
            on_end.run(VoiceEnd::Error);
        });
        if set_handler(&recognizer, "onresult", &result_handler).is_err()
            || set_handler(&recognizer, "onend", &end_handler).is_err()
            || set_handler(&recognizer, "onerror", &error_handler).is_err()
        {
            return false;
        }
        HANDLERS.with(|handlers| {
            if let Ok(mut handlers) = handlers.try_borrow_mut() {
                handlers.extend([result_handler, end_handler, error_handler]);
            }
        });
        let started =
            reflect_fn(&recognizer, "start").is_some_and(|start| start.call0(&recognizer).is_ok());
        if started {
            RECOGNIZER.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    *slot = Some(recognizer);
                }
            });
        }
        started
    }

    pub fn stop() {
        let recognizer =
            RECOGNIZER.with(|slot| slot.try_borrow_mut().ok().and_then(|mut slot| slot.take()));
        if let Some(recognizer) = recognizer {
            if let Some(stop) = reflect_fn(&recognizer, "stop") {
                let _ = stop.call0(&recognizer);
            }
        }
        HANDLERS.with(|handlers| {
            if let Ok(mut handlers) = handlers.try_borrow_mut() {
                handlers.clear();
            }
        });
    }

    fn new_recognizer() -> Option<JsValue> {
        let global = js_sys::global();
        ["SpeechRecognition", "webkitSpeechRecognition"]
            .iter()
            .find_map(|name| {
                Reflect::get(&global, &key(name))
                    .ok()
                    .and_then(|ctor| ctor.dyn_into::<js_sys::Function>().ok())
                    .and_then(|ctor| Reflect::construct(&ctor, &js_sys::Array::new()).ok())
            })
    }

    fn set_handler(recognizer: &JsValue, name: &str, handler: &Handler) -> Result<(), JsValue> {
        Reflect::set(recognizer, &key(name), handler.as_ref().unchecked_ref()).map(|_| ())
    }

    fn reflect_fn(target: &JsValue, name: &str) -> Option<js_sys::Function> {
        Reflect::get(target, &key(name))
            .ok()
            .and_then(|function| function.dyn_into::<js_sys::Function>().ok())
    }

    fn key(name: &str) -> JsValue {
        JsValue::from_str(name)
    }

    /// Transcript of the newest result, or `None` when the event is empty.
    ///
    /// Indices stay JS numbers: no float reaches Rust arithmetic and no cast
    /// crosses the boundary (RS-04-friendly DOM glue).
    fn final_transcript(event: &JsValue) -> Option<String> {
        let results = Reflect::get(event, &key("results")).ok()?;
        let length = Reflect::get(&results, &key("length")).ok()?.as_f64()?;
        let last = Reflect::get(&results, &JsValue::from_f64(length - 1.0)).ok()?;
        let first = Reflect::get(&last, &JsValue::from_f64(0.0)).ok()?;
        let transcript = Reflect::get(&first, &key("transcript")).ok()?;
        transcript
            .as_string()
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::ids::RecipeId;
    use sazn_core::num::Seconds;
    use sazn_proto::Step;

    use super::{
        apply_command, parse_command, VoiceBarState, VoiceCommand, VoiceFeedback, PHRASES,
    };
    use crate::cook::session::CookSession;

    fn session() -> CookSession {
        let steps = vec![
            Step {
                text: "Sofríe la cebolla".to_owned(),
                timer: Some(Seconds::new(300)),
                temperature: None,
            },
            Step {
                text: "Añade el tomate".to_owned(),
                timer: None,
                temperature: None,
            },
            Step {
                text: "Reduce la salsa".to_owned(),
                timer: Some(Seconds::new(90)),
                temperature: None,
            },
        ];
        CookSession::start(RecipeId(1), "Salsa".to_owned(), 2, &steps, 0, 1_700_000_000)
    }

    #[test]
    fn every_phrase_is_already_normalized() {
        // The table is matched against normalized transcripts; a phrase with
        // an accent or uppercase would never match.
        for (phrase, _) in PHRASES {
            assert_eq!(sazn_core::normalize::normalize(phrase), *phrase, "{phrase}");
        }
    }

    #[test]
    fn spanish_catalan_and_english_commands_parse() {
        for (spoken, expected) in [
            ("Siguiente", VoiceCommand::Next),
            ("paso siguiente", VoiceCommand::Next),
            ("Següent", VoiceCommand::Next),
            ("atrás", VoiceCommand::Previous),
            ("Enrere", VoiceCommand::Previous),
            ("go back", VoiceCommand::Previous),
            ("temporizador", VoiceCommand::ToggleTimer),
            ("Temporitzador", VoiceCommand::ToggleTimer),
            ("start the timer", VoiceCommand::ToggleTimer),
            ("reiniciar temporizador", VoiceCommand::ResetTimer),
            ("reset timer", VoiceCommand::ResetTimer),
            ("repetir", VoiceCommand::Repeat),
            ("Repeteix", VoiceCommand::Repeat),
            ("silenci", VoiceCommand::Stop),
        ] {
            assert_eq!(parse_command(spoken), Some(expected), "{spoken}");
        }
    }

    #[test]
    fn matching_is_accent_and_case_insensitive() {
        assert_eq!(parse_command("  SIGUIENTE  "), Some(VoiceCommand::Next));
        assert_eq!(parse_command("ATRÁS"), Some(VoiceCommand::Previous));
        assert_eq!(
            parse_command("Reinícia el temporizador"),
            Some(VoiceCommand::ResetTimer)
        );
    }

    #[test]
    fn phrases_match_whole_words_only() {
        assert_eq!(parse_command("nextdoor"), None);
        assert_eq!(parse_command("the nextdoor neighbor"), None);
        // A phrase inside a longer sentence still matches.
        assert_eq!(
            parse_command("ok, next step please"),
            Some(VoiceCommand::Next)
        );
    }

    #[test]
    fn unknown_or_empty_text_goes_to_the_server() {
        assert_eq!(parse_command(""), None);
        assert_eq!(parse_command("   "), None);
        assert_eq!(parse_command("how much salt should I add?"), None);
    }

    #[test]
    fn the_most_specific_phrase_wins() {
        // Reset must not degrade to the bare timer toggle.
        assert_eq!(
            parse_command("reiniciar temporizador"),
            Some(VoiceCommand::ResetTimer)
        );
        assert_eq!(
            parse_command("temporizador"),
            Some(VoiceCommand::ToggleTimer)
        );
    }

    #[test]
    fn states_have_stable_codes_and_labels() {
        assert_eq!(VoiceBarState::default(), VoiceBarState::Idle);
        assert_eq!(VoiceBarState::Idle.code(), "idle");
        assert_eq!(VoiceBarState::Listening.code(), "listening");
        assert_eq!(VoiceBarState::Muted.code(), "muted");
        assert_eq!(VoiceBarState::Idle.label_key(), "voice.idle");
        assert_eq!(VoiceBarState::Listening.label_key(), "voice.listening");
        assert_eq!(VoiceBarState::Muted.label_key(), "voice.muted");
    }

    #[test]
    fn commands_have_stable_codes() {
        for command in VoiceCommand::ALL {
            assert_ne!(command.code(), "");
            assert!(!command.code().contains(' '));
        }
        for feedback in [
            VoiceFeedback::Next,
            VoiceFeedback::Previous,
            VoiceFeedback::TimerStarted,
            VoiceFeedback::TimerPaused,
            VoiceFeedback::TimerReset,
            VoiceFeedback::NoTimer,
            VoiceFeedback::Boundary,
            VoiceFeedback::Repeat,
            VoiceFeedback::Stopped,
        ] {
            assert!(feedback.message_key().starts_with("voice.feedback."));
        }
    }

    #[test]
    fn step_commands_move_and_report_boundaries() {
        let mut session = session();
        assert_eq!(
            apply_command(&mut session, VoiceCommand::Next, 3, 0),
            VoiceFeedback::Next
        );
        assert_eq!(session.step, 1);
        assert_eq!(
            apply_command(&mut session, VoiceCommand::Previous, 3, 0),
            VoiceFeedback::Previous
        );
        assert_eq!(session.step, 0);
        // At the first step, going back reports the boundary without moving.
        assert_eq!(
            apply_command(&mut session, VoiceCommand::Previous, 3, 0),
            VoiceFeedback::Boundary
        );
        assert_eq!(session.step, 0);
    }

    #[test]
    fn timer_commands_control_the_current_step_timer() {
        let mut session = session();
        let now = 1_700_000_000;
        // Step 0 owns timer 0.
        assert_eq!(
            apply_command(&mut session, VoiceCommand::ToggleTimer, 3, now),
            VoiceFeedback::TimerStarted
        );
        assert_eq!(session.running_timer_count(), 1);
        assert_eq!(
            apply_command(&mut session, VoiceCommand::ToggleTimer, 3, now),
            VoiceFeedback::TimerPaused
        );
        assert_eq!(session.running_timer_count(), 0);
        assert_eq!(
            apply_command(&mut session, VoiceCommand::ResetTimer, 3, now),
            VoiceFeedback::TimerReset
        );
        // Step 1 has no timer: the command reports it instead of guessing.
        session.step = 1;
        assert_eq!(
            apply_command(&mut session, VoiceCommand::ToggleTimer, 3, now),
            VoiceFeedback::NoTimer
        );
        assert_eq!(
            apply_command(&mut session, VoiceCommand::ResetTimer, 3, now),
            VoiceFeedback::NoTimer
        );
    }

    #[test]
    fn repeat_and_stop_change_no_session_state() {
        let mut session = session();
        let before = session.clone();
        assert_eq!(
            apply_command(&mut session, VoiceCommand::Repeat, 3, 0),
            VoiceFeedback::Repeat
        );
        assert_eq!(
            apply_command(&mut session, VoiceCommand::Stop, 3, 0),
            VoiceFeedback::Stopped
        );
        assert_eq!(session, before);
    }
}
