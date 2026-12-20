//! SSR tests for the R17 client plumbing: auth gate, plans and the speak
//! control with a server session.
//!
//! They assert rendered markup in es/ca/en and that no session token, price or
//! numeric plan limit reaches the client.

use std::sync::Arc;

use leptos::prelude::*;
use sazn_web::app::PageData;
use sazn_web::auth::{AuthTokenStore, MemoryAuthTokenStore, SessionToken};
use sazn_web::components::{
    AuthGate, BillingClient, FakeBillingClient, PlusActions, SpeakStepButton,
};
use sazn_web::cook::{FakeSpeechClient, SpeechClient};
use sazn_web::i18n::Locale;
use sazn_web::screens::PlansScreen;
use sazn_web::ssr::render_page;
use sazn_web::state::ScreenState;
use sazn_web::theme::Theme;
use sazn_web::transport::HttpTransports;

const ALL_LOCALES: [Locale; 3] = [Locale::Es, Locale::Ca, Locale::En];

/// Fixture credential. It must never appear in rendered markup.
const TOKEN: &str = "jwt-header.payload.signature";

/// Renders one view with the locale (and any extra context) in scope.
fn render_with<F, V>(locale: Locale, setup: impl FnOnce(), build: F) -> String
where
    F: FnOnce() -> V,
    V: IntoView + 'static,
{
    Owner::new().with(|| {
        provide_context(locale);
        setup();
        build().into_any().to_html()
    })
}

/// Session store of a signed-in tab.
fn signed_in() -> Arc<dyn AuthTokenStore> {
    let store = MemoryAuthTokenStore::new();
    if let Some(token) = SessionToken::new(TOKEN) {
        store.save(&token);
    }
    Arc::new(store)
}

/// Session store of a signed-out tab.
fn signed_out() -> Arc<dyn AuthTokenStore> {
    Arc::new(MemoryAuthTokenStore::new())
}

#[test]
fn auth_gate_states_are_clear_in_three_locales() {
    for (locale, title, sign_in) in [
        (Locale::Es, "Inicia sesión para continuar", "Iniciar sesión"),
        (Locale::Ca, "Inicia sessió per continuar", "Inicia sessió"),
        (Locale::En, "Sign in to continue", "Sign in"),
    ] {
        let out = render_with(
            locale,
            || provide_context(signed_out()),
            || {
                view! {
                    <AuthGate>
                        <p>"protected"</p>
                    </AuthGate>
                }
            },
        );
        assert!(
            out.contains("data-auth=\"signed-out\""),
            "{locale:?}: {out}"
        );
        assert!(out.contains(title), "{locale:?}: {out}");
        assert!(out.contains(sign_in), "{locale:?}: {out}");
        assert!(out.contains("href=\"/login\""), "{locale:?}: {out}");
        assert!(!out.contains("protected"), "{locale:?}: {out}");

        let inside = render_with(
            locale,
            || provide_context(signed_in()),
            || {
                view! {
                    <AuthGate>
                        <p>"protected"</p>
                    </AuthGate>
                }
            },
        );
        assert!(
            inside.contains("data-auth=\"signed-in\""),
            "{locale:?}: {inside}"
        );
        assert!(inside.contains("protected"), "{locale:?}: {inside}");
        assert!(!inside.contains(TOKEN), "{locale:?}: {inside}");
    }
}

#[test]
fn plans_screen_is_public_and_never_states_prices_or_limits() {
    for locale in ALL_LOCALES {
        let html = render_with(locale, || {}, || view! { <PlansScreen/> });
        assert!(
            html.contains("data-testid=\"plans-screen\""),
            "{locale:?}: {html}"
        );
        assert!(html.contains("id=\"plans-title\""), "{locale:?}: {html}");
        // The actions need a session: the screen itself gates them.
        assert!(
            html.contains("data-auth=\"signed-out\""),
            "{locale:?}: {html}"
        );
        // Prices and numeric limits live in server configuration
        // (BLUEPRINT §8.1/§8.3), never in the client.
        for forbidden in ["€", "$", "4,99", "39,99", "7,99", "59,99", "price_"] {
            assert!(!html.contains(forbidden), "{forbidden} leaked: {html}");
        }
        // Never a Cook Mode surface: the screen is not immersive.
        assert!(!html.contains("data-cook=\"true\""), "{locale:?}: {html}");
    }
}

#[test]
fn plus_actions_are_gated_and_disabled_without_a_transport() {
    // Signed out: the buttons are not rendered at all.
    let out = render_with(
        Locale::Es,
        || provide_context(signed_out()),
        || {
            view! { <PlusActions/> }
        },
    );
    assert!(out.contains("data-auth=\"signed-out\""), "{out}");
    assert!(!out.contains("Suscribirme"), "{out}");

    // Signed in, no transport (server render): the buttons exist but refuse.
    let out = render_with(
        Locale::Es,
        || provide_context(signed_in()),
        || {
            view! { <PlusActions/> }
        },
    );
    assert!(out.contains("data-auth=\"signed-in\""), "{out}");
    assert!(out.contains("Suscribirme, mensual"), "{out}");
    assert!(out.contains("Suscribirme, anual"), "{out}");
    assert!(out.contains("Gestionar mi suscripción"), "{out}");
    assert!(out.contains("disabled"), "{out}");
    assert!(out.contains("El precio se muestra"), "{out}");

    // Signed in with the fake transport: enabled.
    let client: Arc<dyn BillingClient> = Arc::new(FakeBillingClient::new(Vec::new()));
    let out = render_with(
        Locale::En,
        || provide_context(signed_in()),
        move || {
            view! { <PlusActions client=client/> }
        },
    );
    assert!(out.contains("Subscribe, monthly"), "{out}");
    assert!(out.contains("Manage my subscription"), "{out}");
    assert!(!out.contains("disabled"), "{out}");
    assert!(!out.contains(TOKEN), "{out}");
}

#[test]
fn speak_control_with_a_session_never_renders_the_token() {
    let speech = Arc::new(FakeSpeechClient::new(Vec::new())) as Arc<dyn SpeechClient>;
    let html = render_with(
        Locale::Es,
        || {
            provide_context(signed_in());
            provide_context(speech);
        },
        || {
            view! {
                <SpeakStepButton text=Memo::new(|_| "Sofríe la cebolla".to_owned())/>
            }
        },
    );
    assert!(html.contains("data-testid=\"cook-speak\""), "{html}");
    assert!(!html.contains(TOKEN), "{html}");
    // No upsell inside Cook Mode (RS-24).
    assert!(!html.contains("Ver planes"), "{html}");
}

#[test]
fn the_http_transport_plugs_into_the_billing_actions() {
    // Signed in, the browser transport enables the buttons on the server
    // render too (the fetch itself only runs in the browser), and the
    // credential is never rendered.
    let client: Arc<dyn BillingClient> = Arc::new(HttpTransports::with_base_url(
        "http://127.0.0.1:3000",
        signed_in(),
    ));
    let out = render_with(
        Locale::Es,
        || provide_context(signed_in()),
        move || {
            view! { <PlusActions client=client/> }
        },
    );
    assert!(out.contains("data-auth=\"signed-in\""), "{out}");
    assert!(out.contains("Suscribirme, mensual"), "{out}");
    assert!(!out.contains("disabled"), "{out}");
    assert!(!out.contains(TOKEN), "{out}");

    // Signed out, the gate hides the actions whatever transport exists.
    let client: Arc<dyn BillingClient> = Arc::new(HttpTransports::with_base_url(
        "http://127.0.0.1:3000",
        signed_out(),
    ));
    let out = render_with(
        Locale::Es,
        || provide_context(signed_out()),
        move || {
            view! { <PlusActions client=client/> }
        },
    );
    assert!(out.contains("data-auth=\"signed-out\""), "{out}");
    assert!(!out.contains("Suscribirme"), "{out}");
}

#[test]
fn plans_document_renders_in_three_locales() {
    for locale in ALL_LOCALES {
        let html = render_page(PageData::Plans, ScreenState::Content, locale, Theme::Light);
        assert!(html.starts_with("<!DOCTYPE html>"), "{html}");
        assert!(
            html.contains(&format!("lang=\"{}\"", locale.code())),
            "{html}"
        );
        assert!(html.contains("<main id=\"main\""), "{html}");
        assert!(html.contains("data-testid=\"plans-screen\""), "{html}");
    }
}
