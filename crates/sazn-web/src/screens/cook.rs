//! Cook Mode screen (RS-22/24/26/27): always-on, interruption-free cooking.
//!
//! Everything is client-local: the screen never waits for the network, never
//! shows a paywall and never opens a blocking modal. The session persists
//! locally on every change, so reopening resumes exactly where the cook left
//! off.

use std::sync::Arc;

use leptos::prelude::*;
use sazn_proto::{Ingredient, Step};

use crate::components::{
    CookModeControls, CookModeExitButton, CookStepView, EmptyState, ErrorState,
    IngredientChecklist, SafetyPersistPill, Skeleton, SkeletonKind, TimerBar, VoiceCommandBar,
    WakeLockNote,
};
use crate::cook::safety::{CookSafety, OfflineSafety};
use crate::cook::session::CookSession;
use crate::cook::store::CookSessionStore;
use crate::cook::wake_lock::{self, WakeLockStatus};
use crate::i18n::{t_args, tr, use_locale};
use crate::state::ScreenState;

/// Cook Mode screen, covering all six UI states.
#[component]
pub fn CookModeScreen(
    /// Screen state.
    state: ScreenState,
    /// Live session: step, timers, text size, checklist, servings.
    session: CookSession,
    /// Steps of the recipe.
    steps: Vec<Step>,
    /// Ingredients of the recipe.
    ingredients: Vec<Ingredient>,
    /// Household safety shown by the persistent pill.
    safety: CookSafety,
    /// Wall clock at render, seconds since the Unix epoch.
    now_epoch_s: i64,
    /// Previously saved session for this recipe, if any.
    #[prop(default = None)]
    resumable: Option<CookSession>,
    /// Local store used to resume and persist; absent on the server render.
    #[prop(optional)]
    store: Option<Arc<dyn CookSessionStore>>,
    /// Offline verdict verification: embedded key, engine version and local
    /// store. When present, the safety pill shows the verified cache or
    /// `Unknown`, never the unverified prop.
    #[prop(optional)]
    offline: Option<OfflineSafety>,
) -> impl IntoView {
    let recipe_href = format!("/recipe/{}", session.recipe_id.0);
    let session_signal = RwSignal::new(session);
    let now = RwSignal::new(now_epoch_s);
    let resumable = RwSignal::new(resumable);
    let wake = RwSignal::new(WakeLockStatus::Pending);
    let total_steps = steps.len();

    let safety = match &offline {
        Some(offline) => {
            let checked = offline.check(session_signal.get_untracked().recipe_id, now_epoch_s);
            CookSafety::from_check(&checked)
        }
        None => safety,
    };

    let persist = {
        let store = store.clone();
        Callback::new(move |()| {
            if let Some(store) = &store {
                store.save(&session_signal.get_untracked());
            }
        })
    };
    let resume = Callback::new(move |()| {
        if let Some(saved) = resumable.get_untracked() {
            session_signal.set(saved);
            persist.run(());
            resumable.set(None);
        }
    });
    install_browser_effects(session_signal, now, wake, resumable, store);

    let cook = view! {
        <div
            class="cook"
            style=move || format!("--cook-text-px: {}", session_signal.get().text_size_px)
        >
            // Every page needs a level-1 heading; Cook Mode hides it visually
            // because the step text is the only thing that should be seen.
            <h1 class="visually-hidden">{move || session_signal.get().recipe_title}</h1>
            <SafetyPersistPill safety=safety/>
            <CookResumeBanner resumable=resumable total=total_steps resume=resume/>
            <header class="cook-header">
                <CookModeExitButton href=recipe_href/>
            </header>
            <CookStepView steps=steps session=session_signal/>
            <CookModeControls
                session=session_signal
                total_steps=total_steps
                persist=persist
            />
            <VoiceCommandBar
                session=session_signal
                total_steps=total_steps
                now=now
                persist=persist
            />
            <IngredientChecklist
                ingredients=ingredients
                session=session_signal
                persist=persist
            />
            <WakeLockNote status=wake/>
            <TimerBar session=session_signal now=now persist=persist/>
        </div>
    };

    let main = match &state {
        ScreenState::Loading => view! {
            <div class="cook-loading" aria-busy="true" aria-label=tr("cook.loading")>
                <Skeleton kind=SkeletonKind::Title/>
                <Skeleton kind=SkeletonKind::Text/>
            </div>
        }
        .into_any(),
        ScreenState::Empty => view! {
            <EmptyState
                title=tr("detail.empty_title").to_string()
                body=tr("detail.empty_body").to_string()
                action_href="/"
                action_label=tr("action.back_library").to_string()
            />
        }
        .into_any(),
        ScreenState::Error => view! {
            <ErrorState
                title=tr("detail.error_title").to_string()
                body=tr("detail.error_body").to_string()
                retry_href="/"
            />
        }
        .into_any(),
        ScreenState::Content | ScreenState::Offline | ScreenState::Restricted { .. } => {
            cook.into_any()
        }
    };
    view! {
        <section class="screen cook-screen" data-state=state.code()>
            {main}
        </section>
    }
}

/// Banner offering to resume a saved cook; the hero CTA of a reopened session.
#[component]
fn CookResumeBanner(
    /// Saved session signal; cleared once resumed.
    resumable: RwSignal<Option<CookSession>>,
    /// Total number of steps.
    total: usize,
    /// Applies the saved session.
    resume: Callback<()>,
) -> impl IntoView {
    let locale = use_locale();
    let banner = move || {
        resumable.get().map(|saved| {
            let number = saved.step.saturating_add(1).to_string();
            let total = total.to_string();
            view! {
                <div
                    class="cook-resume clay-panel"
                    role="region"
                    aria-label=tr("cook.resume_title")
                >
                    <p class="cook-resume__title">{tr("cook.resume_title")}</p>
                    <p class="data-small">
                        {t_args(
                            locale,
                            "cook.step_of",
                            &[("number", &number), ("total", &total)],
                        )}
                    </p>
                    <button
                        type="button"
                        class="button button--primary cook-target"
                        on:click=move |_| resume.run(())
                    >
                        {tr("cook.resume_action")}
                    </button>
                </div>
            }
        })
    };
    view! { {banner} }
}

/// Browser-only wiring: the one-second tick, the wake lock and the resume
/// lookup. None of it runs during server rendering.
fn install_browser_effects(
    session: RwSignal<CookSession>,
    now: RwSignal<i64>,
    wake: RwSignal<WakeLockStatus>,
    resumable: RwSignal<Option<CookSession>>,
    store: Option<Arc<dyn CookSessionStore>>,
) {
    Effect::new(move |_| {
        #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
        {
            let Ok(handle) = set_interval_with_handle(
                move || {
                    now.set(crate::cook::clock::now_epoch_s());
                    wake_lock::maintain(wake);
                },
                std::time::Duration::from_secs(1),
            ) else {
                return;
            };
            on_cleanup(move || handle.clear());
        }
        #[cfg(not(all(target_arch = "wasm32", feature = "hydrate")))]
        {
            let _ = (now, wake);
        }
    });
    Effect::new(move |_| {
        wake_lock::install(wake);
    });
    Effect::new(move |_| {
        if let Some(store) = &store {
            if let Some(saved) = store.load(session.get_untracked().recipe_id) {
                resumable.set(Some(saved));
            }
        }
    });
}
