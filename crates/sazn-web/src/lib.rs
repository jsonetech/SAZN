//! SAZN web client: Leptos SSR + hydrate.
//!
//! Rendering mode is chosen by feature:
//!
//! - `ssr` (default): server render and the SSR tests.
//! - `hydrate`: the wasm client, built with
//!   `--no-default-features --features hydrate`.
//!
//! Exactly one must be active at a time; Leptos requires it.
//!
//! Styles live in `style/tokens.css` (the only place with literal colors)
//! and `style/app.css` (tokens only).
#![forbid(unsafe_code)]
// Leptos components return views consumed inline and take props by value so
// the generated view can move them into closures; both shapes are inherent to
// the framework, not to this code.
#![allow(clippy::must_use_candidate, clippy::needless_pass_by_value)]

pub mod app;
pub mod components;
pub mod format;
pub mod i18n;
pub mod screens;
pub mod shell;
pub mod state;
pub mod theme;

#[cfg(feature = "ssr")]
pub mod ssr;

/// Hydrates the app in the browser.
///
/// R10 ships the SSR screens and their markup; the page data for hydration
/// arrives with the server integration, and Cook Mode interactivity is R11.
/// Until then this installs the panic hook so the wasm build is diagnosable.
#[cfg(feature = "hydrate")]
pub fn hydrate() {
    console_error_panic_hook::set_once();
}
