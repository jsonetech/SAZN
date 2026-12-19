//! Local persistence of Cook Mode sessions.
//!
//! Sessions are stored on the device, one per recipe, so Cook Mode works
//! offline and resumes after a reload. The web build backs this with
//! `IndexedDB` (the documented local store); the trait keeps the UI independent
//! of the backend, so the round-trip is testable with the in-memory fake.

use std::collections::BTreeMap;
use std::sync::Mutex;

use sazn_core::ids::RecipeId;

use crate::cook::session::CookSession;

/// Local store for Cook Mode sessions, one per recipe.
pub trait CookSessionStore: Send + Sync {
    /// Saved session for `recipe_id`.
    fn load(&self, recipe_id: RecipeId) -> Option<CookSession>;
    /// Inserts or replaces the session of its recipe.
    fn save(&self, session: &CookSession);
    /// Deletes the saved session of `recipe_id`.
    fn clear(&self, recipe_id: RecipeId);
}

/// In-memory [`CookSessionStore`], for tests and server rendering.
#[derive(Debug, Default)]
pub struct MemoryCookStore {
    sessions: Mutex<BTreeMap<u64, CookSession>>,
}

impl MemoryCookStore {
    /// Empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of saved sessions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Whether nothing is saved yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Locks the map; a poisoned lock still yields the data (RS-07).
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, CookSession>> {
        self.sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl CookSessionStore for MemoryCookStore {
    fn load(&self, recipe_id: RecipeId) -> Option<CookSession> {
        self.lock().get(&recipe_id.0).cloned()
    }

    fn save(&self, session: &CookSession) {
        self.lock().insert(session.recipe_id.0, session.clone());
    }

    fn clear(&self, recipe_id: RecipeId) {
        self.lock().remove(&recipe_id.0);
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::ids::RecipeId;
    use sazn_proto::Step;

    use super::{CookSessionStore, MemoryCookStore};
    use crate::cook::session::CookSession;
    use crate::cook::timer::TimerState;

    fn session(recipe: u64) -> CookSession {
        let steps = vec![Step {
            text: "Cuece".into(),
            timer: Some(sazn_core::num::Seconds::new(300)),
            temperature: None,
        }];
        CookSession::start(RecipeId(recipe), "Sopa".into(), 4, &steps, 2, 1_000)
    }

    #[test]
    fn saved_session_round_trips() {
        let store = MemoryCookStore::new();
        assert!(store.is_empty());
        let session = session(7);
        store.save(&session);
        assert_eq!(store.len(), 1);
        assert_eq!(store.load(RecipeId(7)), Some(session));
        assert_eq!(store.load(RecipeId(8)), None);
    }

    #[test]
    fn saving_again_replaces_the_older_session() {
        let store = MemoryCookStore::new();
        let mut session = session(7);
        store.save(&session);
        session.step = 1;
        session.set_text_size(36);
        session.toggle_timer(0, 1_000);
        store.save(&session);
        assert_eq!(store.len(), 1);
        assert_eq!(store.load(RecipeId(7)), Some(session));
    }

    #[test]
    fn clear_removes_only_that_recipe() {
        let store = MemoryCookStore::new();
        store.save(&session(1));
        store.save(&session(2));
        store.clear(RecipeId(1));
        assert_eq!(store.load(RecipeId(1)), None);
        assert!(store.load(RecipeId(2)).is_some());
        store.clear(RecipeId(2));
        assert!(store.is_empty());
    }

    #[test]
    fn a_reopened_cook_resumes_exactly_where_it_stopped() {
        // First visit: the cook advances, starts a timer and enlarges the text.
        let store = MemoryCookStore::new();
        let mut before = session(9);
        before.step_forward(3);
        before.set_text_size(38);
        before.toggle_checked(1);
        before.toggle_timer(0, 2_000);
        store.save(&before);

        // Later visit: the screen loads the stored session and resumes it.
        let resumed = store.load(RecipeId(9));
        let Some(mut resumed) = resumed else {
            unreachable!("the session was saved");
        };
        assert_eq!(resumed.step, 1);
        assert_eq!(resumed.text_size_px, 38);
        assert!(resumed.is_checked(1));
        assert_eq!(
            resumed.timers.first().map(|t| t.state),
            Some(TimerState::Running)
        );
        // The absolute instant survived, so the countdown did not restart.
        assert_eq!(
            resumed.timers.first().map(|t| t.remaining_s(2_100)),
            Some(sazn_core::num::Seconds::new(200))
        );
        resumed.tick(2_301);
        assert_eq!(
            resumed.timers.first().map(|t| t.state),
            Some(TimerState::Finished)
        );
    }
}
