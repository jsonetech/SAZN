//! Client-side session plumbing for authenticated server calls (R17).
//!
//! The web client never mints, refreshes or decides anything about the
//! session: the server verifies the bearer token (`sazn-server::auth`) and the
//! client only stores what the OIDC flow handed it. Components depend on
//! [`AuthTokenStore`], tests use the in-memory fake, and the browser wiring is
//! hydrate-only: the server build has no global store, so a page renders
//! signed out unless a token is provided explicitly.
//!
//! The token is a secret. Its [`std::fmt::Debug`] is redacted and it is never
//! rendered, logged or persisted: it lives in memory for the lifetime of the
//! tab (PRIVACY.md allows no JS-readable token storage).

use std::fmt;
use std::sync::Mutex;

use leptos::prelude::use_context;

/// Bearer credential of the signed-in session.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionToken(String);

impl SessionToken {
    /// Wraps a non-empty token.
    ///
    /// Empty input is rejected: an empty bearer credential is always a bug,
    /// never a session.
    #[must_use]
    pub fn new(raw: impl Into<String>) -> Option<Self> {
        let raw = raw.into();
        (!raw.is_empty()).then_some(Self(raw))
    }

    /// The raw credential, for the `Authorization` header only.
    ///
    /// Callers must pass it straight to the transport: never to a log, a
    /// rendered attribute or a URL.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionToken(<redacted>)")
    }
}

/// Storage of the session credential.
///
/// Same shape as [`crate::cook::CookSessionStore`]: the UI depends on the
/// trait, tests use the in-memory fake and the browser backend stays behind
/// the hydrate build.
pub trait AuthTokenStore: Send + Sync {
    /// Current credential, `None` when signed out.
    fn load(&self) -> Option<SessionToken>;
    /// Inserts or replaces the credential.
    fn save(&self, token: &SessionToken);
    /// Forgets the credential (sign-out).
    fn clear(&self);
}

/// In-memory [`AuthTokenStore`]: the browser wiring and the test fake.
#[derive(Debug, Default)]
pub struct MemoryAuthTokenStore {
    token: Mutex<Option<SessionToken>>,
}

impl MemoryAuthTokenStore {
    /// Empty store (signed out).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Locks the slot; a poisoned lock still yields the data (RS-07).
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<SessionToken>> {
        self.token
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl AuthTokenStore for MemoryAuthTokenStore {
    fn load(&self) -> Option<SessionToken> {
        self.lock().clone()
    }

    fn save(&self, token: &SessionToken) {
        *self.lock() = Some(token.clone());
    }

    fn clear(&self) {
        *self.lock() = None;
    }
}

/// Reads the session store provided by the app, if any.
///
/// The hydrate build falls back to the browser tab's in-memory session; the
/// server build never does, because a process-wide store there would leak one
/// visitor's credential into another visitor's render.
#[must_use]
pub fn use_auth_store() -> Option<std::sync::Arc<dyn AuthTokenStore>> {
    if let Some(store) = use_context::<std::sync::Arc<dyn AuthTokenStore>>() {
        return Some(store);
    }
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    {
        Some(browser_session())
    }
    #[cfg(not(all(target_arch = "wasm32", feature = "hydrate")))]
    {
        None
    }
}

/// The browser tab's session store, created once.
///
/// Hydrate-only: the OIDC flow seeds it after signing in and the tab keeps it
/// in memory. A reload without a silent refresh leaves the tab signed out,
/// which the gate states plainly instead of guessing.
#[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
#[must_use]
pub fn browser_session() -> std::sync::Arc<dyn AuthTokenStore> {
    static SESSION: std::sync::LazyLock<std::sync::Arc<MemoryAuthTokenStore>> =
        std::sync::LazyLock::new(|| std::sync::Arc::new(MemoryAuthTokenStore::new()));
    let concrete: &std::sync::Arc<MemoryAuthTokenStore> = &SESSION;
    let store: std::sync::Arc<MemoryAuthTokenStore> = std::sync::Arc::clone(concrete);
    let store: std::sync::Arc<dyn AuthTokenStore> = store;
    store
}

#[cfg(test)]
mod tests {
    use super::{AuthTokenStore, MemoryAuthTokenStore, SessionToken};

    fn token() -> SessionToken {
        SessionToken::new("jwt-header.payload.signature").unwrap_or_else(|| {
            // `new` only rejects empty input, and the fixture is not empty.
            unreachable!("the fixture token is not empty")
        })
    }

    #[test]
    fn empty_tokens_are_rejected() {
        assert_eq!(SessionToken::new(""), None);
        assert!(SessionToken::new("a").is_some());
    }

    #[test]
    fn a_token_round_trips_through_the_store() {
        let store = MemoryAuthTokenStore::new();
        assert_eq!(store.load(), None);
        store.save(&token());
        assert_eq!(store.load(), Some(token()));
        store.save(&SessionToken::new("second").unwrap_or(token()));
        assert_eq!(
            store.load().as_ref().map(SessionToken::expose),
            Some("second")
        );
        store.clear();
        assert_eq!(store.load(), None);
    }

    #[test]
    fn debug_never_prints_the_credential() {
        let rendered = format!("{:?}", token());
        assert_eq!(rendered, "SessionToken(<redacted>)");
        assert!(!rendered.contains("jwt-header"));
        let store = MemoryAuthTokenStore::new();
        store.save(&token());
        assert!(!format!("{store:?}").contains("jwt-header"));
    }
}
