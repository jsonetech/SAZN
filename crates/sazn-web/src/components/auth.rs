//! Authentication gate for protected actions (R17).
//!
//! The gate only reflects the session: it never mints one and never decides a
//! plan. Signed out, it states what is missing and offers the sign-in link;
//! signed in, it renders the protected content unchanged.

use leptos::prelude::*;

use crate::auth::use_auth_store;
use crate::components::icon::{Icon, IconName};
use crate::i18n::tr;

/// Renders its children only when a session token exists.
///
/// The signed-out branch is a visible, non-blocking state with a way forward;
/// it is never a modal and never hides content the plan already grants.
#[component]
pub fn AuthGate(
    /// Where the sign-in action leads. The OIDC login route is deployment
    /// configuration, not part of this crate, so the caller can override it.
    #[prop(default = "/login")]
    sign_in_href: &'static str,
    /// Protected content.
    children: Children,
) -> impl IntoView {
    let signed_in = use_auth_store().and_then(|store| store.load()).is_some();
    if signed_in {
        view! {
            <div class="auth-gate" data-testid="auth-gate" data-auth="signed-in">
                {children()}
            </div>
        }
        .into_any()
    } else {
        view! {
            <section
                class="auth-gate state state--empty"
                data-testid="auth-gate"
                data-auth="signed-out"
                aria-label=tr("auth.signed_out_title")
            >
                <Icon name=IconName::Lock/>
                <h2 class="state__title">{tr("auth.signed_out_title")}</h2>
                <p class="state__body">{tr("auth.signed_out_body")}</p>
                <a class="button button--primary" href=sign_in_href>
                    {tr("auth.sign_in")}
                </a>
            </section>
        }
        .into_any()
    }
}
