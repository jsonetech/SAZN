//! Local persistence of cached, signed verdicts.
//!
//! The browser build backs this store with `IndexedDB` (the documented local
//! source of truth, DESIGN.md §A.2.1); the trait keeps verification and the UI
//! independent of the backend, so the round-trip is testable with the
//! in-memory fake. `rexie` is not available offline, so the web backend lands
//! when the dependency can be fetched.

use std::collections::BTreeMap;
use std::sync::Mutex;

use sazn_core::ids::RecipeId;

use crate::verdict::CachedReceipt;

/// Local store of signed verdicts, one per recipe.
pub trait VerdictStore: Send + Sync {
    /// Cached verdict of `recipe_id`.
    fn load(&self, recipe_id: RecipeId) -> Option<CachedReceipt>;
    /// Inserts or replaces the cached verdict of a recipe.
    fn save(&self, recipe_id: RecipeId, cached: &CachedReceipt);
    /// Deletes the cached verdict of `recipe_id`.
    fn clear(&self, recipe_id: RecipeId);
}

/// In-memory [`VerdictStore`], for tests and server rendering.
#[derive(Debug, Default)]
pub struct MemoryVerdictStore {
    entries: Mutex<BTreeMap<u64, CachedReceipt>>,
}

impl MemoryVerdictStore {
    /// Empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of cached verdicts.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Whether nothing is cached yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Locks the map; a poisoned lock still yields the data (RS-07).
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, CachedReceipt>> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl VerdictStore for MemoryVerdictStore {
    fn load(&self, recipe_id: RecipeId) -> Option<CachedReceipt> {
        self.lock().get(&recipe_id.0).cloned()
    }

    fn save(&self, recipe_id: RecipeId, cached: &CachedReceipt) {
        self.lock().insert(recipe_id.0, cached.clone());
    }

    fn clear(&self, recipe_id: RecipeId) {
        self.lock().remove(&recipe_id.0);
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::ids::RecipeId;
    use sazn_proto::{SafetyEvaluation, VerdictFreshness};
    use sazn_receipt::SignedReceipt;

    use super::{MemoryVerdictStore, VerdictStore};
    use crate::verdict::CachedReceipt;

    fn cached(recipe: u64) -> CachedReceipt {
        CachedReceipt {
            verdict: SafetyEvaluation {
                by_member: Vec::new(),
                rts: sazn_proto::RtsLabel::Review,
                freshness: VerdictFreshness::Fresh,
                evaluated_at_epoch_s: i64::try_from(recipe).unwrap_or(0),
                engine_version: "safety-0.1.0".to_owned(),
            },
            receipt: SignedReceipt {
                receipt: serde_json::json!({ "seq": recipe }),
                payload_sha256: String::new(),
                signature_hex: String::new(),
                public_key_hex: String::new(),
                kid: String::new(),
                alg: "Ed25519".to_owned(),
            },
            pubkey_id: "0000000000000000".to_owned(),
        }
    }

    #[test]
    fn saved_verdicts_round_trip_and_replace() {
        let store = MemoryVerdictStore::new();
        assert!(store.is_empty());
        let first = cached(7);
        store.save(RecipeId(7), &first);
        assert_eq!(store.len(), 1);
        assert_eq!(store.load(RecipeId(7)), Some(first.clone()));
        assert_eq!(store.load(RecipeId(8)), None);
        let mut second = first;
        second.pubkey_id = "1111111111111111".to_owned();
        store.save(RecipeId(7), &second);
        assert_eq!(store.len(), 1);
        assert_eq!(store.load(RecipeId(7)), Some(second));
    }

    #[test]
    fn clear_removes_only_that_recipe() {
        let store = MemoryVerdictStore::new();
        store.save(RecipeId(1), &cached(1));
        store.save(RecipeId(2), &cached(2));
        store.clear(RecipeId(1));
        assert_eq!(store.load(RecipeId(1)), None);
        assert!(store.load(RecipeId(2)).is_some());
        store.clear(RecipeId(2));
        assert!(store.is_empty());
    }
}
