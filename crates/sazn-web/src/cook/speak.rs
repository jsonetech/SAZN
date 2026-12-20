//! Reading Cook Mode steps aloud (BLUEPRINT §7.1, R15).
//!
//! The device's own speech synthesizer reads the step: no network, no key and
//! no audio leaving the device. The server's metered TTS endpoint
//! (`sazn-server::tts`) is the path for clients without a local voice.
//!
//! The control never auto-speaks and never touches the timer bar: it is a
//! user-initiated toggle whose status is a polite live region, while the timer
//! bar keeps its assertive one (RS-26). A browser without a synthesizer gets
//! the [`SpeakState::Unsupported`] fallback and the step stays on screen.

use crate::i18n::Locale;

/// State of the speak control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeakState {
    /// Not speaking; the control is ready.
    #[default]
    Idle,
    /// The step is being read aloud.
    Speaking,
    /// The browser has no speech synthesizer.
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

/// Browser implementation: the `SpeechSynthesis` API.
///
/// Everything goes through `js_sys::Reflect` so no `web-sys` binding is
/// needed, matching the voice and wake-lock glue. Synthesis runs on the
/// device: the text never reaches SAZN's servers.
#[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
mod imp {
    use js_sys::Reflect;
    use wasm_bindgen::{JsCast, JsValue};

    use crate::i18n::Locale;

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

    pub fn stop() {
        if let Some(synthesis) = synthesis() {
            if let Some(cancel) = reflect_fn(&synthesis, "cancel") {
                let _ = cancel.call0(&synthesis);
            }
        }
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
    use super::{speak, stop_speaking, SpeakState};
    use crate::i18n::Locale;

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
    }
}
