//! Cook Mode surfaces (DESIGN.md §6): the giant step, the sticky timer bar,
//! the persistent safety pill and the 24-40 px text slider.
//!
//! Every control is a 64 px target (RS-22), every state is announced, and
//! nothing here can block the cook: the safety pill is informational, the
//! timer bar only reports and the screen has no modal.

use leptos::prelude::*;
use sazn_core::num::Seconds;
use sazn_proto::{Ingredient, SafetyStatus, Step};

use crate::components::content::scaled_amount;
use crate::components::icon::{Icon, IconName};
use crate::components::safety::reason_texts;
use crate::components::speak::SpeakStepButton;
use crate::cook::safety::CookSafety;
use crate::cook::session::{CookSession, TEXT_SIZE_MAX_PX, TEXT_SIZE_MIN_PX, TEXT_SIZE_STEP_PX};
use crate::cook::timer::{CookTimer, TimerState};
use crate::cook::wake_lock::WakeLockStatus;
use crate::format::timer_readout;
use crate::i18n::{t_args, t_plural, template, tr, use_locale};

/// Persistent safety pill (RS-27).
///
/// It is always visible, keeps the household status plus its reasons, and is
/// purely informational: not a dialog, no controls, and CSS makes it
/// click-through so it can never block the cook. Color is reinforcement only:
/// icon + text + `aria-label`.
#[component]
pub fn SafetyPersistPill(
    /// Household safety for the cooked recipe.
    safety: CookSafety,
) -> impl IntoView {
    let locale = use_locale();
    let status = safety.effective_status();
    let (icon, text_key) = match status {
        SafetyStatus::Safe => (IconName::CheckCircle, "household.safe"),
        SafetyStatus::Warning => (IconName::AlertTriangle, "household.warning"),
        SafetyStatus::Unknown => (IconName::HelpCircle, "household.unknown"),
    };
    let status_text = template(locale, text_key);
    let reasons = reason_texts(locale, &safety.reasons);
    let reasons_joined = reasons.join(", ");
    let aria = if reasons_joined.is_empty() {
        t_args(locale, "cook.safety_aria_plain", &[("status", status_text)])
    } else {
        t_args(
            locale,
            "cook.safety_aria",
            &[("status", status_text), ("reasons", &reasons_joined)],
        )
    };
    view! {
        <div
            class="cook-safety-pill"
            role="status"
            aria-live="polite"
            aria-label=aria
            data-status=status.code()
            data-testid="cook-safety-pill"
        >
            <Icon name=icon/>
            <span class="cook-safety-pill__text">{status_text}</span>
            {(!reasons.is_empty()).then(|| view! {
                <span class="cook-safety-pill__reasons data-small">{reasons_joined}</span>
            })}
        </div>
    }
}

/// The giant current step (RS-16): large type, never truncated.
#[component]
pub fn CookStepView(
    /// All steps of the recipe.
    steps: Vec<Step>,
    /// Session signal holding the current step.
    session: RwSignal<CookSession>,
) -> impl IntoView {
    let locale = use_locale();
    let total = steps.len();
    let text = Memo::new(move |_| {
        let index = usize::try_from(session.get().step).unwrap_or(usize::MAX);
        steps
            .get(index)
            .map(|step| step.text.clone())
            .unwrap_or_default()
    });
    let counter = move || {
        let number = session.get().step.saturating_add(1);
        t_args(
            locale,
            "cook.step_of",
            &[
                ("number", &number.to_string()),
                ("total", &total.to_string()),
            ],
        )
    };
    view! {
        <section class="cook-step" aria-live="polite" aria-labelledby="cook-step-text">
            <p class="cook-step__counter data-small">{counter}</p>
            <h2 id="cook-step-text" class="cook-step__text" tabindex="-1">{move || text.get()}</h2>
            <SpeakStepButton text=text/>
        </section>
    }
}

/// Direction of a step advance control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepDirection {
    /// Back to the previous step.
    Previous,
    /// Forward to the next step.
    Next,
}

/// Previous/next step control, a 64 px target.
#[component]
pub fn StepAdvanceButton(
    /// Which way it moves.
    direction: StepDirection,
    /// Total number of steps.
    total: usize,
    /// Session signal.
    session: RwSignal<CookSession>,
    /// Persists the session after a change.
    persist: Callback<()>,
) -> impl IntoView {
    let (key, icon) = match direction {
        StepDirection::Previous => ("cook.prev", IconName::ChevronLeft),
        StepDirection::Next => ("cook.next", IconName::ChevronRight),
    };
    let onclick = move |_| {
        session.update(|session| match direction {
            StepDirection::Previous => session.step_back(),
            StepDirection::Next => session.step_forward(total),
        });
        persist.run(());
    };
    let disabled = move || {
        let step = usize::try_from(session.get().step).unwrap_or(usize::MAX);
        match direction {
            StepDirection::Previous => step == 0,
            StepDirection::Next => step.saturating_add(1) >= total,
        }
    };
    view! {
        <button
            type="button"
            class="button cook-target step-advance"
            aria-disabled=move || disabled().to_string()
            on:click=onclick
        >
            <Icon name=icon/>
            {tr(key)}
        </button>
    }
}

/// Text size slider, 24-40 px (RS-16), persisted with the session.
#[component]
pub fn CookModeTextSizeSlider(
    /// Session signal.
    session: RwSignal<CookSession>,
    /// Persists the session after a change.
    persist: Callback<()>,
) -> impl IntoView {
    let locale = use_locale();
    view! {
        <div class="cook-text-size">
            <label class="cook-text-size__label data-small" for="cook-text-size">
                {tr("cook.text_size")}
            </label>
            <input
                id="cook-text-size"
                class="cook-target cook-text-size__input"
                type="range"
                min=TEXT_SIZE_MIN_PX.to_string()
                max=TEXT_SIZE_MAX_PX.to_string()
                step=TEXT_SIZE_STEP_PX.to_string()
                prop:value=move || session.get().text_size_px.to_string()
                on:input=move |event| {
                    let raw = event_target_value(&event);
                    if let Ok(value) = raw.parse::<u32>() {
                        session.update(|session| session.set_text_size(value));
                        persist.run(());
                    }
                }
            />
            <output class="cook-text-size__value data-small" for="cook-text-size">
                {move || {
                    let size = session.get().text_size_px.to_string();
                    t_args(locale, "cook.text_size_value", &[("size", &size)])
                }}
            </output>
        </div>
    }
}

/// The 64 px control cluster: step advance and text size.
#[component]
pub fn CookModeControls(
    /// Session signal.
    session: RwSignal<CookSession>,
    /// Total number of steps.
    total_steps: usize,
    /// Persists the session after a change.
    persist: Callback<()>,
) -> impl IntoView {
    view! {
        <div class="cook-controls" data-testid="cook-controls">
            <div class="cook-controls__row">
                <StepAdvanceButton
                    direction=StepDirection::Previous
                    total=total_steps
                    session=session
                    persist=persist
                />
                <StepAdvanceButton
                    direction=StepDirection::Next
                    total=total_steps
                    session=session
                    persist=persist
                />
            </div>
            <CookModeTextSizeSlider session=session persist=persist/>
        </div>
    }
}

/// Exit link: the only way out of Cook Mode, always a 64 px target.
#[component]
pub fn CookModeExitButton(
    /// Recipe path to return to.
    href: String,
) -> impl IntoView {
    view! {
        <a class="back-link cook-target" href=href data-testid="cook-exit">
            <Icon name=IconName::ChevronLeft/>
            {tr("cook.exit")}
        </a>
    }
}

/// One ingredient with a 64 px checkbox; the session keeps the state.
#[component]
pub fn IngredientCheckbox(
    /// Ingredient to show.
    ingredient: Ingredient,
    /// Position in the checklist.
    index: usize,
    /// Session signal.
    session: RwSignal<CookSession>,
    /// Persists the session after a change.
    persist: Callback<()>,
) -> impl IntoView {
    let locale = use_locale();
    let id = format!("cook-ingredient-{index}");
    let label_for = id.clone();
    let amount_source = ingredient.clone();
    let amount = move || {
        let current = session.get();
        scaled_amount(
            locale,
            &amount_source,
            current.original_servings,
            current.servings,
        )
        .0
    };
    view! {
        <li class="cook-ingredient" data-testid="cook-ingredient">
            <input
                id=id
                class="cook-target cook-ingredient__box"
                type="checkbox"
                prop:checked=move || session.get().is_checked(index)
                on:change=move |_| {
                    session.update(|session| session.toggle_checked(index));
                    persist.run(());
                }
            />
            <label class="cook-ingredient__label" for=label_for>
                <span class="cook-ingredient__amount data-readout">{amount}</span>
                <span class="cook-ingredient__name">{ingredient.name}</span>
            </label>
        </li>
    }
}

/// Servings control of Cook Mode: changes the session, which rescales every
/// checklist amount through `sazn-core`.
#[component]
pub fn CookServingsStepper(
    /// Session signal.
    session: RwSignal<CookSession>,
    /// Persists the session after a change.
    persist: Callback<()>,
) -> impl IntoView {
    let locale = use_locale();
    let change = move |delta: i64| {
        session.update(|session| {
            let current = i64::from(session.servings);
            let next = u32::try_from((current + delta).max(1)).unwrap_or(1);
            session.set_servings(next);
        });
        persist.run(());
    };
    view! {
        <div class="cook-servings" role="group" aria-label=tr("detail.servings_label")>
            <button
                type="button"
                class="button cook-target"
                aria-label=tr("detail.servings_decrease")
                on:click=move |_| change(-1)
            >
                "-"
            </button>
            <output class="cook-servings__value data-readout" aria-live="polite">
                {move || t_plural(locale, "meta.servings", session.get().servings)}
            </output>
            <button
                type="button"
                class="button cook-target"
                aria-label=tr("detail.servings_increase")
                on:click=move |_| change(1)
            >
                "+"
            </button>
        </div>
    }
}

/// Checklist of ingredients with a prepared counter.
#[component]
pub fn IngredientChecklist(
    /// Ingredients of the recipe.
    ingredients: Vec<Ingredient>,
    /// Session signal.
    session: RwSignal<CookSession>,
    /// Persists the session after a change.
    persist: Callback<()>,
) -> impl IntoView {
    let locale = use_locale();
    let total = ingredients.len();
    let rows = ingredients
        .into_iter()
        .enumerate()
        .map(|(index, ingredient)| {
            view! {
                <IngredientCheckbox
                    ingredient=ingredient
                    index=index
                    session=session
                    persist=persist
                />
            }
        })
        .collect_view();
    view! {
        <section class="cook-ingredients" aria-labelledby="cook-ingredients-title">
            <h2 id="cook-ingredients-title" class="cook-section__title">
                {tr("detail.ingredients")}
            </h2>
            <CookServingsStepper session=session persist=persist/>
            <p class="data-small" aria-live="polite">
                {move || {
                    let done = session.get().checked_count().to_string();
                    t_args(
                        locale,
                        "cook.checked_progress",
                        &[("done", &done), ("total", &total.to_string())],
                    )
                }}
            </p>
            <ul class="cook-ingredient-list">{rows}</ul>
        </section>
    }
}

/// Start/pause/resume and reset buttons of one timer, 64 px targets.
#[component]
fn TimerActions(
    /// Timer id within the session.
    id: u32,
    /// 1-based step number used in the accessible names.
    step_number: u32,
    /// Wall clock signal, updated every second.
    now: RwSignal<i64>,
    /// Session signal.
    session: RwSignal<CookSession>,
    /// Persists the session after a change.
    persist: Callback<()>,
) -> impl IntoView {
    let locale = use_locale();
    let action_key = Memo::new(move |_| {
        let timers = session.get();
        match timers.timers.iter().find(|timer| timer.id == id) {
            Some(timer) if timer.state == TimerState::Running => "cook.timer_pause",
            Some(timer)
                if timer.state == TimerState::Paused
                    && timer.paused_remaining_s < timer.duration_s =>
            {
                "cook.timer_resume"
            }
            _ => "cook.timer_start",
        }
    });
    let action_label = Memo::new(move |_| template(locale, action_key.get()));
    let toggle_aria = move || {
        t_args(
            locale,
            "cook.timer_aria",
            &[
                ("action", action_label.get()),
                ("number", &step_number.to_string()),
            ],
        )
    };
    view! {
        <div class="timer-chip__actions">
            <button
                type="button"
                class="button cook-target timer-chip__toggle"
                aria-label=toggle_aria
                on:click=move |_| {
                    session.update(|session| session.toggle_timer(id, now.get_untracked()));
                    persist.run(());
                }
            >
                <Icon name=IconName::Clock/>
                <span>{move || action_label.get()}</span>
            </button>
            <button
                type="button"
                class="button cook-target timer-chip__reset"
                aria-label=t_args(
                    locale,
                    "cook.timer_reset_aria",
                    &[("number", &step_number.to_string())],
                )
                on:click=move |_| {
                    session.update(|session| session.reset_timer(id));
                    persist.run(());
                }
            >
                <Icon name=IconName::Refresh/>
                <span>{tr("cook.timer_reset")}</span>
            </button>
        </div>
    }
}

/// One timer in the sticky bar: readout plus 64 px start/pause and reset.
///
/// The ticking readout is `aria-live="off"` so the assertive bar announces
/// state changes (finished) instead of every second.
#[component]
pub fn TimerChip(
    /// Timer to render.
    timer: CookTimer,
    /// Wall clock signal, updated every second.
    now: RwSignal<i64>,
    /// Session signal.
    session: RwSignal<CookSession>,
    /// Persists the session after a change.
    persist: Callback<()>,
) -> impl IntoView {
    let locale = use_locale();
    let id = timer.id;
    let step_number = timer.step_index.saturating_add(1);
    let state = Memo::new(move |_| {
        session
            .get()
            .timers
            .iter()
            .find(|timer| timer.id == id)
            .map_or(TimerState::Paused, |timer| timer.state)
    });
    let remaining = Memo::new(move |_| {
        session
            .get()
            .timers
            .iter()
            .find(|timer| timer.id == id)
            .map_or(Seconds::new(0), |timer| timer.remaining_s(now.get()))
    });
    view! {
        <li
            class="timer-chip"
            data-timer-id=id.to_string()
            data-timer-state=move || state.get().code()
        >
            <span class="timer-chip__label data-small">
                {t_args(locale, "cook.timer_step", &[("number", &step_number.to_string())])}
            </span>
            <span class="timer-chip__readout data-readout" aria-live="off">
                {move || timer_readout(remaining.get())}
            </span>
            <TimerActions
                id=id
                step_number=step_number
                now=now
                session=session
                persist=persist
            />
            {move || {
                (state.get() == TimerState::Finished)
                    .then(|| {
                        view! {
                            <p class="timer-chip__finished data-small">
                                {t_args(
                                    locale,
                                    "cook.timer_finished",
                                    &[("number", &step_number.to_string())],
                                )}
                            </p>
                        }
                    })
            }}
        </li>
    }
}

/// Sticky timer bar (RS-26): always reachable, `aria-live="assertive"`, one
/// chip per concurrent timer (three or more at once).
#[component]
pub fn TimerBar(
    /// Session signal.
    session: RwSignal<CookSession>,
    /// Wall clock signal, updated every second.
    now: RwSignal<i64>,
    /// Persists the session after a change.
    persist: Callback<()>,
) -> impl IntoView {
    view! {
        <section
            class="timer-bar"
            aria-live="assertive"
            aria-atomic="false"
            aria-label=tr("cook.timers")
            data-testid="timer-bar"
        >
            <h2 class="timer-bar__title data-small">{tr("cook.timers")}</h2>
            {move || {
                let timers = session.get().timers;
                if timers.is_empty() {
                    view! {
                        <p class="timer-bar__none data-small">{tr("cook.timers_none")}</p>
                    }
                        .into_any()
                } else {
                    view! {
                        <ul class="timer-bar__list">
                            {timers
                                .into_iter()
                                .map(|timer| {
                                    view! {
                                        <TimerChip
                                            timer=timer
                                            now=now
                                            session=session
                                            persist=persist
                                        />
                                    }
                                })
                                .collect_view()}
                        </ul>
                    }
                        .into_any()
                }
            }}
        </section>
    }
}

/// Fallback note when the screen cannot be kept awake; empty when it can.
#[component]
pub fn WakeLockNote(
    /// Wake lock status signal.
    status: RwSignal<WakeLockStatus>,
) -> impl IntoView {
    let locale = use_locale();
    view! {
        <p
            class="cook-wake-note data-small"
            aria-live="polite"
            data-wake-lock=move || status.get().code()
        >
            {move || status.get().fallback_note_key().map(|key| template(locale, key))}
        </p>
    }
}
