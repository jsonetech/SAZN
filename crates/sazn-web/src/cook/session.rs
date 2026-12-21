//! Resumable Cook Mode session.
//!
//! The session is everything a cook needs to come back after a reload or a
//! dead battery: current step, timers (with absolute instants), text size,
//! servings and the ingredient checklist. It is plain integer data and
//! serializes to JSON for local persistence.

use sazn_core::ids::RecipeId;
use sazn_proto::Step;
use serde::{Deserialize, Serialize};

use crate::cook::timer::{CookTimer, TimerState};

/// Smallest allowed step text size, in pixels (RS-16).
pub const TEXT_SIZE_MIN_PX: u32 = 24;
/// Largest allowed step text size, in pixels (RS-16).
pub const TEXT_SIZE_MAX_PX: u32 = 40;
/// Slider increment, in pixels.
pub const TEXT_SIZE_STEP_PX: u32 = 2;
/// Default step text size, in pixels.
pub const TEXT_SIZE_DEFAULT_PX: u32 = 28;

/// One cooking session for one recipe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookSession {
    /// Recipe being cooked.
    pub recipe_id: RecipeId,
    /// Title kept in the session so a resumed cook renders offline.
    pub recipe_title: String,
    /// Servings the recipe quantities refer to.
    pub original_servings: u32,
    /// Servings selected by the cook.
    pub servings: u32,
    /// 0-based current step.
    pub step: u32,
    /// Step text size in pixels, always within the slider grid.
    pub text_size_px: u32,
    /// Checklist of prepared ingredients, one flag per ingredient.
    pub checked: Vec<bool>,
    /// Timers, running concurrently.
    pub timers: Vec<CookTimer>,
    /// Server recipe reference (UUID text) when the page that started the
    /// cook knew it. `sazn-core`'s numeric id has not converged with the
    /// server id yet, so it is absent otherwise and the cook stays local.
    pub recipe_ref: Option<String>,
    /// Last local write, seconds since the Unix epoch.
    pub updated_at_epoch_s: i64,
}

impl CookSession {
    /// Starts a session for a recipe, seeding one timer per timed step.
    #[must_use]
    pub fn start(
        recipe_id: RecipeId,
        recipe_title: String,
        original_servings: u32,
        steps: &[Step],
        ingredient_count: usize,
        now_epoch_s: i64,
    ) -> Self {
        let mut timers = Vec::new();
        for (index, step) in steps.iter().enumerate() {
            if let Some(duration) = step.timer {
                let step_index = u32::try_from(index).unwrap_or(u32::MAX);
                let id = u32::try_from(timers.len()).unwrap_or(u32::MAX);
                timers.push(CookTimer::new(id, step_index, duration));
            }
        }
        Self {
            recipe_id,
            recipe_title,
            original_servings,
            servings: original_servings.max(1),
            step: 0,
            text_size_px: TEXT_SIZE_DEFAULT_PX,
            checked: vec![false; ingredient_count],
            timers,
            recipe_ref: None,
            updated_at_epoch_s: now_epoch_s,
        }
    }

    /// Records the server recipe reference so the cook can be mirrored to
    /// `POST /api/cook-sessions`.
    pub fn set_recipe_ref(&mut self, reference: impl Into<String>) {
        self.recipe_ref = Some(reference.into());
    }

    /// Number of timers in the session.
    #[must_use]
    pub fn timer_count(&self) -> usize {
        self.timers.len()
    }

    /// How many timers are currently running.
    #[must_use]
    pub fn running_timer_count(&self) -> usize {
        self.timers
            .iter()
            .filter(|timer| timer.state == TimerState::Running)
            .count()
    }

    /// Clamps a requested text size to the slider grid: 24–40 px, even.
    #[must_use]
    pub fn normalize_text_size(value: u32) -> u32 {
        let clamped = value.clamp(TEXT_SIZE_MIN_PX, TEXT_SIZE_MAX_PX);
        clamped - clamped.rem_euclid(TEXT_SIZE_STEP_PX)
    }

    /// Sets the text size through [`Self::normalize_text_size`].
    pub fn set_text_size(&mut self, value: u32) {
        self.text_size_px = Self::normalize_text_size(value);
    }

    /// Moves one step forward, clamped to the last step of `total`.
    pub fn step_forward(&mut self, total: usize) {
        let last = u32::try_from(total.saturating_sub(1)).unwrap_or(u32::MAX);
        self.step = self.step.saturating_add(1).min(last);
    }

    /// Moves one step back, clamped at the first step.
    pub fn step_back(&mut self) {
        self.step = self.step.saturating_sub(1);
    }

    /// Sets servings, clamped to `1..=24` like the detail stepper.
    pub fn set_servings(&mut self, servings: u32) {
        self.servings = servings.clamp(1, 24);
    }

    /// Toggles one checklist entry; out-of-range indexes are ignored.
    pub fn toggle_checked(&mut self, index: usize) {
        if let Some(flag) = self.checked.get_mut(index) {
            *flag = !*flag;
        }
    }

    /// Whether one ingredient is marked as prepared.
    #[must_use]
    pub fn is_checked(&self, index: usize) -> bool {
        self.checked.get(index).copied().unwrap_or(false)
    }

    /// Number of prepared ingredients.
    #[must_use]
    pub fn checked_count(&self) -> usize {
        self.checked.iter().filter(|flag| **flag).count()
    }

    /// Starts or pauses one timer; unknown ids are ignored.
    pub fn toggle_timer(&mut self, id: u32, now_epoch_s: i64) {
        if let Some(timer) = self.timers.iter_mut().find(|timer| timer.id == id) {
            timer.toggle(now_epoch_s);
        }
    }

    /// Resets one timer; unknown ids are ignored.
    pub fn reset_timer(&mut self, id: u32) {
        if let Some(timer) = self.timers.iter_mut().find(|timer| timer.id == id) {
            timer.reset();
        }
    }

    /// Advances every running timer and returns the ids that just finished.
    pub fn tick(&mut self, now_epoch_s: i64) -> Vec<u32> {
        let mut finished = Vec::new();
        for timer in &mut self.timers {
            if timer.tick(now_epoch_s) {
                finished.push(timer.id);
            }
        }
        finished
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::ids::RecipeId;
    use sazn_core::num::Seconds;
    use sazn_proto::Step;

    use super::{CookSession, TEXT_SIZE_DEFAULT_PX, TEXT_SIZE_MAX_PX, TEXT_SIZE_MIN_PX};
    use crate::cook::timer::TimerState;

    fn steps() -> Vec<Step> {
        vec![
            Step {
                text: "Sofríe la cebolla".into(),
                timer: Some(Seconds::new(300)),
                temperature: None,
            },
            Step {
                text: "Añade el tomate".into(),
                timer: None,
                temperature: None,
            },
            Step {
                text: "Cuece a fuego lento".into(),
                timer: Some(Seconds::new(600)),
                temperature: None,
            },
            Step {
                text: "Reduce la salsa".into(),
                timer: Some(Seconds::new(90)),
                temperature: None,
            },
        ]
    }

    fn session() -> CookSession {
        CookSession::start(
            RecipeId(7),
            "Sopa de castañas".into(),
            4,
            &steps(),
            3,
            1_000,
        )
    }

    #[test]
    fn start_seeds_one_timer_per_timed_step_and_the_checklist() {
        let session = session();
        assert_eq!(session.timer_count(), 3);
        let step_indexes: Vec<u32> = session
            .timers
            .iter()
            .map(|timer| timer.step_index)
            .collect();
        assert_eq!(step_indexes, vec![0, 2, 3]);
        assert_eq!(session.checked.len(), 3);
        assert!(!session.is_checked(0));
        assert_eq!(session.step, 0);
        assert_eq!(session.servings, 4);
        assert_eq!(session.text_size_px, TEXT_SIZE_DEFAULT_PX);
    }

    #[test]
    fn text_size_stays_on_the_slider_grid() {
        for (input, expected) in [
            (0, TEXT_SIZE_MIN_PX),
            (23, TEXT_SIZE_MIN_PX),
            (24, 24),
            (25, 24),
            (29, 28),
            (39, 38),
            (40, TEXT_SIZE_MAX_PX),
            (u32::MAX, TEXT_SIZE_MAX_PX),
        ] {
            assert_eq!(CookSession::normalize_text_size(input), expected, "{input}");
        }
        let mut session = session();
        session.set_text_size(37);
        assert_eq!(session.text_size_px, 36);
    }

    #[test]
    fn step_navigation_clamps_at_both_ends() {
        let mut session = session();
        session.step_back();
        assert_eq!(session.step, 0);
        for _ in 0..10 {
            session.step_forward(4);
        }
        assert_eq!(session.step, 3);
        session.step_back();
        assert_eq!(session.step, 2);
        // A recipe without steps clamps the step back to the first one.
        let mut empty = session.clone();
        empty.step_forward(0);
        assert_eq!(empty.step, 0);
    }

    #[test]
    fn servings_are_clamped_like_the_detail_stepper() {
        let mut session = session();
        session.set_servings(0);
        assert_eq!(session.servings, 1);
        session.set_servings(99);
        assert_eq!(session.servings, 24);
        session.set_servings(8);
        assert_eq!(session.servings, 8);
    }

    #[test]
    fn checklist_toggles_and_ignores_out_of_range() {
        let mut session = session();
        session.toggle_checked(1);
        assert!(session.is_checked(1));
        assert_eq!(session.checked_count(), 1);
        session.toggle_checked(1);
        assert!(!session.is_checked(1));
        session.toggle_checked(99);
        assert_eq!(session.checked_count(), 0);
    }

    #[test]
    fn timers_toggle_reset_and_tick_independently() {
        let mut session = session();
        session.toggle_timer(0, 1_000);
        session.toggle_timer(1, 1_000);
        assert_eq!(session.running_timer_count(), 2);
        assert_eq!(session.tick(1_100), Vec::<u32>::new());
        // First timer (300 s from 1_000) rings at 1_300; second at 1_600.
        assert_eq!(session.tick(1_301), vec![0]);
        assert_eq!(
            session.timers.first().map(|timer| timer.state),
            Some(TimerState::Finished)
        );
        session.reset_timer(0);
        assert_eq!(
            session.timers.first().map(|timer| timer.state),
            Some(TimerState::Paused)
        );
        session.toggle_timer(99, 0);
    }

    #[test]
    fn session_round_trips_through_json() {
        let mut session = session();
        session.step_forward(4);
        session.set_text_size(36);
        session.set_servings(6);
        session.toggle_checked(0);
        session.toggle_timer(0, 1_000);
        let Ok(json) = serde_json::to_string(&session) else {
            unreachable!("session must serialize");
        };
        assert!(!json.contains('.'), "no floats in the session: {json}");
        let Ok(back) = serde_json::from_str::<CookSession>(&json) else {
            unreachable!("session must deserialize");
        };
        assert_eq!(back, session);
    }
}
