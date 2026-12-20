//! Speak-aloud control for Cook Mode (BLUEPRINT §7.1, R15/R17).
//!
//! One 64 px toggle that reads the current step with the best available
//! voice: the server speech client when a session exists, the device
//! synthesizer otherwise. Its status is a polite live region: the assertive
//! timer bar is never interrupted (RS-26), and nothing speaks on its own
//! (RS-24).

use std::sync::Arc;

use leptos::prelude::*;

use crate::auth::use_auth_store;
use crate::components::icon::{Icon, IconName};
use crate::cook::speak::{
    play_speech, speak, speak_step, stop_speaking, SpeakRoute, SpeakState, SpeechClient,
    SpeechOutcome,
};
use crate::i18n::{tr, use_locale};

/// Toggle that reads the current step aloud.
///
/// The text is a memo so the control follows the step: a change stops the
/// previous utterance instead of letting it play over the new step.
#[component]
pub fn SpeakStepButton(
    /// Text of the current step; changes with the step.
    text: Memo<String>,
    /// Initial state; SSR tests use it to pin each rendered state.
    #[prop(default = SpeakState::Idle)]
    initial_state: SpeakState,
) -> impl IntoView {
    let locale = use_locale();
    let signed_in = use_auth_store().and_then(|store| store.load()).is_some();
    // Absent on the server render: then the device synthesizer is the only
    // voice, exactly as before the server path existed.
    let speech = use_context::<Arc<dyn SpeechClient>>();
    let state = RwSignal::new(initial_state);
    // Bumped on every new request, stop or step change: a late server answer
    // only applies when it belongs to the latest one.
    let generation = RwSignal::new(0_u32);
    let invalidate = move || generation.update(|value| *value = value.wrapping_add(1));
    let toggle = Callback::new(move |()| {
        invalidate();
        if state.get_untracked() == SpeakState::Speaking {
            stop_speaking();
            state.set(SpeakState::Idle);
            return;
        }
        let current = generation.get_untracked();
        let requested = text.get_untracked();
        let answer = Callback::new(move |outcome: SpeechOutcome| {
            if generation.get_untracked() != current {
                return; // the step changed or the cook stopped meanwhile
            }
            let spoken = match outcome {
                // Playback is the only use of the audio: it is never shown.
                SpeechOutcome::Audio(speech) => {
                    play_speech(&speech) || speak(locale, &text.get_untracked())
                }
                // The server could not speak it: the device is the fallback.
                SpeechOutcome::Failed(_) => speak(locale, &text.get_untracked()),
            };
            if spoken {
                state.set(SpeakState::Speaking);
            } else {
                state.set(SpeakState::Unsupported);
            }
        });
        match speak_step(locale, &requested, signed_in, speech.as_deref(), answer) {
            // The state changes when the server answer arrives.
            SpeakRoute::Server => {}
            SpeakRoute::Device => state.set(SpeakState::Speaking),
            SpeakRoute::Unsupported => state.set(SpeakState::Unsupported),
        }
    });
    // Moving to another step stops the old one: the previous text must not
    // keep playing. The state is read untracked, so pressing the button does
    // not retrigger this.
    Effect::new(move |_| {
        let _ = text.get();
        invalidate();
        if state.get_untracked() == SpeakState::Speaking {
            stop_speaking();
            state.set(SpeakState::Idle);
        }
    });
    on_cleanup(stop_speaking);
    view! {
        <div
            class="cook-speak"
            data-testid="cook-speak"
            data-speak-state=move || state.get().code()
            role="group"
            aria-label=tr("speak.aria")
        >
            <button
                type="button"
                class="button cook-target cook-speak__toggle"
                aria-pressed=move || (state.get() == SpeakState::Speaking).to_string()
                on:click=move |_| toggle.run(())
            >
                <Icon name=IconName::Volume/>
                <span>{move || tr(state.get().label_key())}</span>
            </button>
            // Kept in the DOM from the start so assistive tech registers it
            // before its content changes. Polite: it queues behind the
            // assertive timer announcements, never cuts them.
            <p
                class="cook-speak__status data-small"
                role="status"
                aria-live="polite"
                aria-atomic="true"
            >
                {move || {
                    state
                        .get()
                        .status_key()
                        .map(|key| tr(key).to_owned())
                        .unwrap_or_default()
                }}
            </p>
        </div>
    }
}
