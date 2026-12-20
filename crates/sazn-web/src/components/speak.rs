//! Speak-aloud control for Cook Mode (BLUEPRINT §7.1, R15).
//!
//! One 64 px toggle that reads the current step with the device synthesizer.
//! Its status is a polite live region: the assertive timer bar is never
//! interrupted (RS-26), and nothing speaks on its own (RS-24).

use leptos::prelude::*;

use crate::components::icon::{Icon, IconName};
use crate::cook::speak::{speak, stop_speaking, SpeakState};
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
    let state = RwSignal::new(initial_state);
    let toggle = Callback::new(move |()| {
        if state.get_untracked() == SpeakState::Speaking {
            stop_speaking();
            state.set(SpeakState::Idle);
            return;
        }
        if speak(locale, &text.get_untracked()) {
            state.set(SpeakState::Speaking);
        } else {
            // No synthesizer: the step stays on screen and the note explains.
            state.set(SpeakState::Unsupported);
        }
    });
    // Moving to another step stops the old one: the previous text must not
    // keep playing. The state is read untracked, so pressing the button does
    // not retrigger this.
    Effect::new(move |_| {
        let _ = text.get();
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
