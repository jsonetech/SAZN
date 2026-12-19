//! Screen Wake Lock (RS-22): keep the screen on while cooking.
//!
//! The API is optional. When the browser lacks it or the system refuses, Cook
//! Mode keeps working and the UI explains the fallback instead of failing.

use leptos::prelude::RwSignal;

/// Outcome of asking the browser to keep the screen awake.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WakeLockStatus {
    /// Not requested yet (server render).
    #[default]
    Pending,
    /// The screen is kept awake.
    Active,
    /// The browser has no Screen Wake Lock API.
    Unsupported,
    /// The browser or the system refused the request.
    Denied,
}

impl WakeLockStatus {
    /// Stable ASCII code used in `data-wake-lock` and tests.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Unsupported => "unsupported",
            Self::Denied => "denied",
        }
    }

    /// i18n key of the fallback note, when the screen cannot be kept awake.
    #[must_use]
    pub const fn fallback_note_key(self) -> Option<&'static str> {
        match self {
            Self::Unsupported => Some("cook.wake_lock_unsupported"),
            Self::Denied => Some("cook.wake_lock_denied"),
            Self::Pending | Self::Active => None,
        }
    }
}

/// Requests the wake lock and registers its release on cleanup.
///
/// Must be called inside a reactive owner (an effect of the Cook Mode
/// screen); outside the browser it is a no-op.
pub fn install(status: RwSignal<WakeLockStatus>) {
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    imp::install(status);
    #[cfg(not(all(target_arch = "wasm32", feature = "hydrate")))]
    let _ = status;
}

/// Re-acquires the lock after the browser released it (hidden tab, battery
/// saver). Called once per Cook Mode tick; a no-op outside the browser.
pub fn maintain(status: RwSignal<WakeLockStatus>) {
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    imp::maintain(status);
    #[cfg(not(all(target_arch = "wasm32", feature = "hydrate")))]
    let _ = status;
}

/// Browser implementation: `navigator.wakeLock.request("screen")`.
///
/// Everything goes through `js_sys::Reflect` so no `web-sys` binding of the
/// Wake Lock API is needed, matching the documented contract in DESIGN.md.
#[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
mod imp {
    use std::cell::{Cell, RefCell};

    use leptos::prelude::*;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    use super::WakeLockStatus;

    thread_local! {
        /// The sentinel of the current wake lock, when held.
        static SENTINEL: RefCell<Option<JsValue>> = const { RefCell::new(None) };
        /// Whether the screen that owns the lock is still mounted.
        static ALIVE: Cell<bool> = const { Cell::new(true) };
    }

    pub fn install(status: RwSignal<WakeLockStatus>) {
        ALIVE.set(true);
        request(status);
        on_cleanup(|| {
            ALIVE.set(false);
            release();
        });
    }

    pub fn maintain(status: RwSignal<WakeLockStatus>) {
        if status.get_untracked() != WakeLockStatus::Active || document_visible() == Some(false) {
            return;
        }
        let released = SENTINEL.with(|slot| {
            slot.borrow().as_ref().is_none_or(|sentinel| {
                js_sys::Reflect::get(sentinel, &JsValue::from_str("released"))
                    .ok()
                    .and_then(|released| released.as_bool())
                    .unwrap_or(false)
            })
        });
        if released {
            request(status);
        }
    }

    fn request(status: RwSignal<WakeLockStatus>) {
        let Some(wake_lock) = navigator_wake_lock() else {
            status.set(WakeLockStatus::Unsupported);
            return;
        };
        let Ok(request) = js_sys::Reflect::get(&wake_lock, &JsValue::from_str("request")) else {
            status.set(WakeLockStatus::Unsupported);
            return;
        };
        let Ok(request) = request.dyn_into::<js_sys::Function>() else {
            status.set(WakeLockStatus::Unsupported);
            return;
        };
        let Ok(promise) = request.call1(&wake_lock, &JsValue::from_str("screen")) else {
            status.set(WakeLockStatus::Denied);
            return;
        };
        let Ok(promise) = promise.dyn_into::<js_sys::Promise>() else {
            status.set(WakeLockStatus::Denied);
            return;
        };
        leptos::task::spawn_local(async move {
            match JsFuture::from(promise).await {
                Ok(sentinel) => {
                    SENTINEL.with(|slot| {
                        if let Ok(mut slot) = slot.try_borrow_mut() {
                            *slot = Some(sentinel);
                        }
                    });
                    if ALIVE.get() {
                        status.set(WakeLockStatus::Active);
                    } else {
                        release();
                    }
                }
                Err(_) => {
                    if ALIVE.get() {
                        status.set(WakeLockStatus::Denied);
                    }
                }
            }
        });
    }

    fn release() {
        let sentinel =
            SENTINEL.with(|slot| slot.try_borrow_mut().ok().and_then(|mut slot| slot.take()));
        if let Some(sentinel) = sentinel {
            if let Ok(release) = js_sys::Reflect::get(&sentinel, &JsValue::from_str("release")) {
                if let Ok(release) = release.dyn_into::<js_sys::Function>() {
                    let _ = release.call0(&sentinel);
                }
            }
        }
    }

    fn navigator_wake_lock() -> Option<JsValue> {
        let global = js_sys::global();
        let navigator = js_sys::Reflect::get(&global, &JsValue::from_str("navigator")).ok()?;
        let wake_lock = js_sys::Reflect::get(&navigator, &JsValue::from_str("wakeLock")).ok()?;
        (!wake_lock.is_undefined() && !wake_lock.is_null()).then_some(wake_lock)
    }

    fn document_visible() -> Option<bool> {
        let global = js_sys::global();
        let document = js_sys::Reflect::get(&global, &JsValue::from_str("document")).ok()?;
        let state = js_sys::Reflect::get(&document, &JsValue::from_str("visibilityState")).ok()?;
        state.as_string().map(|state| state == "visible")
    }
}

#[cfg(test)]
mod tests {
    use super::WakeLockStatus;

    #[test]
    fn statuses_have_stable_codes() {
        assert_eq!(WakeLockStatus::default(), WakeLockStatus::Pending);
        assert_eq!(WakeLockStatus::Pending.code(), "pending");
        assert_eq!(WakeLockStatus::Active.code(), "active");
        assert_eq!(WakeLockStatus::Unsupported.code(), "unsupported");
        assert_eq!(WakeLockStatus::Denied.code(), "denied");
    }

    #[test]
    fn only_failures_carry_a_fallback_note() {
        assert_eq!(WakeLockStatus::Active.fallback_note_key(), None);
        assert_eq!(WakeLockStatus::Pending.fallback_note_key(), None);
        assert_eq!(
            WakeLockStatus::Unsupported.fallback_note_key(),
            Some("cook.wake_lock_unsupported")
        );
        assert_eq!(
            WakeLockStatus::Denied.fallback_note_key(),
            Some("cook.wake_lock_denied")
        );
    }
}
