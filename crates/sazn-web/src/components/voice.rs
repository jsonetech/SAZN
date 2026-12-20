//! Floating voice command bar for Cook Mode (DESIGN A.5.2).
//!
//! The bar is a `.glass` pill with `Idle`/`Listening`/`Muted` states. Local
//! commands run without network; the conversational half asks the server for
//! a Live API token. Quick actions keep every command reachable with one tap
//! when the microphone is muted or unavailable, so the bar never blocks the
//! cook (RS-24).

use leptos::prelude::*;

use crate::components::icon::{Icon, IconName};
use crate::cook::session::CookSession;
use crate::cook::voice::{
    apply_command, parse_command, start_recognition, stop_recognition, VoiceBarState, VoiceCommand,
    VoiceEnd, VoiceFeedback,
};
use crate::i18n::{tr, use_locale};

/// Floating voice bar with `Idle`/`Listening`/`Muted` states.
#[component]
pub fn VoiceCommandBar(
    /// Live session: commands move steps and control timers.
    session: RwSignal<CookSession>,
    /// Total number of steps.
    total_steps: usize,
    /// Wall clock, shared with the timer bar.
    now: RwSignal<i64>,
    /// Persists the session after a command changes it.
    persist: Callback<()>,
    /// Initial state; SSR tests use it to pin each rendered state.
    #[prop(default = VoiceBarState::Idle)]
    initial_state: VoiceBarState,
) -> impl IntoView {
    let locale = use_locale();
    let state = RwSignal::new(initial_state);
    let transcript = RwSignal::new(String::new());
    let feedback = RwSignal::new(None::<VoiceFeedback>);

    let run = Callback::new(move |command: VoiceCommand| {
        if command == VoiceCommand::Stop {
            stop_recognition();
            state.set(VoiceBarState::Muted);
            feedback.set(Some(VoiceFeedback::Stopped));
            return;
        }
        session.update(|session| {
            let outcome = apply_command(session, command, total_steps, now.get_untracked());
            feedback.set(Some(outcome));
        });
        persist.run(());
    });

    let on_text = Callback::new(move |text: String| {
        transcript.set(text.clone());
        if let Some(command) = parse_command(&text) {
            run.run(command);
        }
    });
    let on_end = Callback::new(move |end: VoiceEnd| {
        if state.get_untracked() != VoiceBarState::Listening {
            return;
        }
        state.set(match end {
            VoiceEnd::Stopped => VoiceBarState::Idle,
            VoiceEnd::Error => VoiceBarState::Muted,
        });
    });
    let toggle_mic = Callback::new(move |()| {
        if state.get_untracked() == VoiceBarState::Listening {
            stop_recognition();
            state.set(VoiceBarState::Idle);
        } else if start_recognition(locale, on_text, on_end) {
            state.set(VoiceBarState::Listening);
        } else {
            // No browser recognition: quick actions are the fallback.
            state.set(VoiceBarState::Muted);
        }
    });
    let toggle_mute = Callback::new(move |()| {
        if state.get_untracked() == VoiceBarState::Muted {
            state.set(VoiceBarState::Idle);
        } else {
            stop_recognition();
            state.set(VoiceBarState::Muted);
        }
    });

    view! {
        <div
            class="voice-bar glass"
            data-testid="voice-bar"
            data-voice-state=move || state.get().code()
            role="group"
            aria-label=tr("voice.aria")
        >
            <VoiceBarControls state=state toggle_mic=toggle_mic toggle_mute=toggle_mute/>
            <VoiceBarStatus transcript=transcript feedback=feedback/>
            {move || {
                (state.get() == VoiceBarState::Muted)
                    .then(|| view! { <QuickActions run=run/> })
            }}
        </div>
    }
}

/// Microphone and mute toggles plus the short state label.
#[component]
fn VoiceBarControls(
    /// Current bar state.
    state: RwSignal<VoiceBarState>,
    /// Starts or stops recognition.
    toggle_mic: Callback<()>,
    /// Pauses or resumes voice.
    toggle_mute: Callback<()>,
) -> impl IntoView {
    view! {
        <div class="voice-bar__row">
            <button
                type="button"
                class="button cook-target voice-bar__mic"
                aria-pressed=move || (state.get() == VoiceBarState::Listening).to_string()
                aria-label=move || {
                    if state.get() == VoiceBarState::Listening {
                        tr("voice.mic_stop")
                    } else {
                        tr("voice.mic_start")
                    }
                }
                on:click=move |_| toggle_mic.run(())
            >
                <Icon name=IconName::Mic/>
            </button>
            <button
                type="button"
                class="button cook-target voice-bar__mute"
                aria-pressed=move || (state.get() == VoiceBarState::Muted).to_string()
                aria-label=move || {
                    if state.get() == VoiceBarState::Muted {
                        tr("voice.unmute")
                    } else {
                        tr("voice.mute")
                    }
                }
                on:click=move |_| toggle_mute.run(())
            >
                <Icon name=IconName::MicOff/>
            </button>
            <p class="voice-bar__state data-small" aria-live="polite">
                {move || tr(state.get().label_key())}
            </p>
        </div>
    }
}

/// What was heard and what the last command did.
#[component]
fn VoiceBarStatus(
    /// Last recognized text.
    transcript: RwSignal<String>,
    /// Outcome of the last command.
    feedback: RwSignal<Option<VoiceFeedback>>,
) -> impl IntoView {
    view! {
        <p class="voice-bar__transcript data-small">
            {move || {
                let heard = transcript.get();
                if heard.is_empty() {
                    tr("voice.transcript_empty").to_owned()
                } else {
                    heard
                }
            }}
        </p>
        <p class="voice-bar__feedback data-small" role="status">
            {move || {
                feedback
                    .get()
                    .map(|outcome| tr(outcome.message_key()).to_owned())
                    .unwrap_or_default()
            }}
        </p>
    }
}

/// One-tap fallback actions, shown while the microphone is muted.
#[component]
fn QuickActions(
    /// Shared command runner.
    run: Callback<VoiceCommand>,
) -> impl IntoView {
    view! {
        <div
            class="voice-bar__quick"
            data-testid="voice-quick-actions"
            role="group"
            aria-label=tr("voice.quick_actions")
        >
            <QuickActionButton
                command=VoiceCommand::Next
                icon=IconName::ChevronRight
                label_key="voice.quick_next"
                run=run
            />
            <QuickActionButton
                command=VoiceCommand::Previous
                icon=IconName::ChevronLeft
                label_key="voice.quick_prev"
                run=run
            />
            <QuickActionButton
                command=VoiceCommand::ToggleTimer
                icon=IconName::Clock
                label_key="voice.quick_timer"
                run=run
            />
        </div>
    }
}

/// One fallback action with a visible label.
#[component]
fn QuickActionButton(
    /// Command it runs.
    command: VoiceCommand,
    /// Decorative glyph.
    icon: IconName,
    /// i18n key of its visible label.
    label_key: &'static str,
    /// Shared command runner.
    run: Callback<VoiceCommand>,
) -> impl IntoView {
    view! {
        <button
            type="button"
            class="button cook-target"
            on:click=move |_| run.run(command)
        >
            <Icon name=icon/>
            {tr(label_key)}
        </button>
    }
}
