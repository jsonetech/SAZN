//! Local persistence of Cook Mode sessions.
//!
//! Sessions are stored on the device, one per recipe, so Cook Mode works
//! offline and resumes after a reload. The web build backs this with
//! `IndexedDB` (the documented local store); the trait keeps the UI independent
//! of the backend, so the round-trip is testable with the in-memory fake.
//!
//! [`RemoteCookStore`] wraps any local store with a best-effort server mirror
//! (`/api/cook-sessions`): Cook Mode never waits for the network (RS-08), so
//! the local write always happens first and the mirror is fire-and-forget.
//! Nothing is mirrored until the session carries the server recipe reference
//! (`CookSession::recipe_ref`), because the numeric client id does not name a
//! server recipe yet.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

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

/// One change mirrored to the server by [`RemoteCookStore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CookSyncEvent {
    /// The progress of a cook changed (`PUT .../progress`).
    Progress {
        /// Server recipe UUID text.
        recipe_ref: String,
        /// The session as persisted locally.
        session: CookSession,
    },
    /// The cook rated the result (`POST .../feedback`).
    Feedback {
        /// Server recipe UUID text.
        recipe_ref: String,
        /// Rating in centi-stars.
        rating_centi: u16,
    },
    /// The cook reached the last step (`POST .../complete`).
    Completed {
        /// Server recipe UUID text.
        recipe_ref: String,
        /// The session as persisted locally.
        session: CookSession,
    },
}

/// Server mirror of Cook Mode.
///
/// Implementations must never block the UI: Cook Mode is offline-first
/// (RS-08) and the local store stays the source of truth. In the browser
/// [`crate::transport::HttpTransports`] implements this over HTTP; tests use
/// a recording fake.
pub trait CookSync: Send + Sync {
    /// Mirrors one event; failures are silent by design.
    fn send(&self, event: CookSyncEvent);
}

/// [`CookSessionStore`] that writes locally and mirrors to the server.
pub struct RemoteCookStore {
    local: Arc<dyn CookSessionStore>,
    sync: Arc<dyn CookSync>,
}

impl RemoteCookStore {
    /// Wraps `local`, forwarding every mirrorable change to `sync`.
    #[must_use]
    pub fn new(local: Arc<dyn CookSessionStore>, sync: Arc<dyn CookSync>) -> Self {
        Self { local, sync }
    }

    /// Records the rating of the recipe's latest cook on the server.
    ///
    /// Does nothing when no locally saved session carries the server recipe
    /// reference: there is nothing addressable to mirror.
    pub fn rate(&self, recipe_id: RecipeId, rating_centi: u16) {
        if let Some(recipe_ref) = self.server_ref(recipe_id) {
            self.sync.send(CookSyncEvent::Feedback {
                recipe_ref,
                rating_centi,
            });
        }
    }

    /// Marks `session` as finished on the server.
    ///
    /// Does nothing when the session carries no server recipe reference.
    pub fn finish(&self, session: &CookSession) {
        if let Some(recipe_ref) = session.recipe_ref.clone() {
            self.sync.send(CookSyncEvent::Completed {
                recipe_ref,
                session: session.clone(),
            });
        }
    }

    /// Server reference of the locally saved session of `recipe_id`.
    fn server_ref(&self, recipe_id: RecipeId) -> Option<String> {
        self.local.load(recipe_id).and_then(|s| s.recipe_ref)
    }
}

impl CookSessionStore for RemoteCookStore {
    fn load(&self, recipe_id: RecipeId) -> Option<CookSession> {
        self.local.load(recipe_id)
    }

    fn save(&self, session: &CookSession) {
        // Local first: Cook Mode must survive with no network (RS-08).
        self.local.save(session);
        if let Some(recipe_ref) = session.recipe_ref.clone() {
            self.sync.send(CookSyncEvent::Progress {
                recipe_ref,
                session: session.clone(),
            });
        }
    }

    fn clear(&self, recipe_id: RecipeId) {
        self.local.clear(recipe_id);
    }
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
    use std::sync::{Arc, Mutex};

    use sazn_core::ids::RecipeId;
    use sazn_proto::Step;

    use super::{CookSessionStore, CookSync, CookSyncEvent, MemoryCookStore, RemoteCookStore};
    use crate::cook::session::CookSession;
    use crate::cook::timer::TimerState;

    /// Fake server mirror: records every event it receives.
    #[derive(Default)]
    struct RecordingSync {
        events: Mutex<Vec<CookSyncEvent>>,
    }

    impl RecordingSync {
        fn events(&self) -> Vec<CookSyncEvent> {
            self.events
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        }
    }

    impl CookSync for RecordingSync {
        fn send(&self, event: CookSyncEvent) {
            self.events
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(event);
        }
    }

    fn session(recipe: u64) -> CookSession {
        let steps = vec![Step {
            text: "Cuece".into(),
            timer: Some(sazn_core::num::Seconds::new(300)),
            temperature: None,
        }];
        CookSession::start(RecipeId(recipe), "Sopa".into(), 4, &steps, 2, 1_000)
    }

    fn remote() -> (RemoteCookStore, Arc<RecordingSync>) {
        let sync = Arc::new(RecordingSync::default());
        let store = RemoteCookStore::new(Arc::new(MemoryCookStore::new()), sync.clone());
        (store, sync)
    }

    #[test]
    fn a_session_without_a_server_reference_stays_local() {
        let (store, sync) = remote();
        let session = session(7);
        store.save(&session);
        // The local store keeps working and nothing is mirrored.
        assert_eq!(store.load(RecipeId(7)), Some(session));
        assert_eq!(sync.events(), Vec::new());
    }

    #[test]
    fn a_referenced_session_is_mirrored_on_every_save() {
        let (store, sync) = remote();
        let mut session = session(7);
        session.set_recipe_ref("8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60");
        store.save(&session);
        session.toggle_checked(1);
        store.save(&session);
        let events = sync.events();
        assert_eq!(events.len(), 2);
        for event in events {
            match event {
                CookSyncEvent::Progress {
                    recipe_ref,
                    session: mirrored,
                } => {
                    assert_eq!(recipe_ref, "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60");
                    assert_eq!(mirrored.recipe_ref.as_deref(), Some(recipe_ref.as_str()));
                }
                other => unreachable!("only progress is mirrored by save: {other:?}"),
            }
        }
        // The local copy is the last saved one.
        assert_eq!(store.load(RecipeId(7)).map(|s| s.is_checked(1)), Some(true));
    }

    #[test]
    fn rating_and_finishing_need_a_stored_reference() {
        let (store, sync) = remote();
        let mut session = session(7);
        // No saved session yet: nothing addressable.
        store.rate(RecipeId(7), 450);
        store.finish(&session);
        assert_eq!(sync.events(), Vec::new());

        session.set_recipe_ref("8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60");
        store.save(&session);
        store.rate(RecipeId(7), 450);
        store.finish(&session);
        let events = sync.events();
        assert_eq!(
            events.get(1),
            Some(&CookSyncEvent::Feedback {
                recipe_ref: "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60".to_owned(),
                rating_centi: 450,
            })
        );
        assert!(matches!(
            events.get(2),
            Some(CookSyncEvent::Completed { .. })
        ));
    }

    #[test]
    fn clearing_removes_only_the_local_copy() {
        let (store, sync) = remote();
        let mut session = session(7);
        session.set_recipe_ref("8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60");
        store.save(&session);
        store.clear(RecipeId(7));
        assert_eq!(store.load(RecipeId(7)), None);
        // Clearing mirrors nothing: the server keeps the session history.
        assert_eq!(sync.events().len(), 1);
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
