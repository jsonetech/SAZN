//! Plans screen: what each plan adds, plus the gated billing actions.
//!
//! The screen never states a price or a numeric limit: both live in server
//! configuration (BLUEPRINT §8.1/§8.3) and are shown by the hosted checkout
//! page. It is reachable from the library's restricted state (`/plans`) and
//! never from Cook Mode (RS-24).

use std::sync::Arc;

use leptos::prelude::*;

use crate::components::billing::{BillingClient, PlusActions};
use crate::i18n::tr;

/// One plan with its name and what it adds.
#[component]
fn PlanCard(
    /// i18n key of the plan name.
    name_key: &'static str,
    /// i18n key of the one-line summary.
    summary_key: &'static str,
    /// Whether this is the highlighted plan.
    #[prop(default = false)]
    featured: bool,
) -> impl IntoView {
    let class = if featured {
        "plan-card clay-panel plan-card--featured"
    } else {
        "plan-card clay-panel"
    };
    view! {
        <li class=class data-featured=featured.to_string()>
            <h2 class="plan-card__name">{tr(name_key)}</h2>
            {featured.then(|| view! {
                <p class="plan-card__badge data-small">{tr("plus.featured")}</p>
            })}
            <p class="plan-card__summary">{tr(summary_key)}</p>
        </li>
    }
}

/// Plans screen, covering the states the library links it from.
#[component]
pub fn PlansScreen(
    /// Billing transport; absent on the server render, where actions stay
    /// disabled.
    #[prop(optional)]
    client: Option<Arc<dyn BillingClient>>,
) -> impl IntoView {
    let actions = match client {
        Some(client) => view! { <PlusActions client=client/> }.into_any(),
        None => view! { <PlusActions/> }.into_any(),
    };
    view! {
        <section class="screen plans" data-testid="plans-screen" aria-labelledby="plans-title">
            <h1 id="plans-title" class="recipe-title">{tr("plus.title")}</h1>
            <p class="state__body">{tr("plus.subtitle")}</p>
            <ul class="plans-grid">
                <PlanCard name_key="plus.free_name" summary_key="plus.free_summary"/>
                <PlanCard name_key="plus.plus_name" summary_key="plus.plus_summary" featured=true/>
                <PlanCard name_key="plus.family_name" summary_key="plus.family_summary"/>
            </ul>
            <p class="data-small">{tr("plus.never_paywalled")}</p>
            {actions}
        </section>
    }
}
