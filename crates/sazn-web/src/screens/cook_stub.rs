//! Cook Mode placeholder.
//!
//! Cook Mode proper (steps, timers, wake lock, offline session) is R11. This
//! screen only keeps the shell navigation whole.

use leptos::prelude::*;
use sazn_core::ids::RecipeId;

use crate::components::icon::{Icon, IconName};
use crate::i18n::tr;

/// Placeholder for the Cook Mode route.
#[component]
pub fn CookModeStub(
    /// Recipe that would be cooked.
    recipe_id: RecipeId,
    /// Title of the recipe.
    recipe_title: String,
) -> impl IntoView {
    let href = format!("/recipe/{}", recipe_id.0);
    view! {
        <section class="screen cook-stub" aria-labelledby="cook-stub-title">
            <a class="back-link" href=href.clone()>
                <Icon name=IconName::ChevronLeft/>
                {tr("action.back_recipe")}
            </a>
            <div class="clay-panel cook-stub__panel">
                <Icon name=IconName::Flame/>
                <h1 id="cook-stub-title" class="recipe-title">{recipe_title}</h1>
                <p>{tr("cook.stub_title")}</p>
                <p class="data-small">{tr("cook.stub_body")}</p>
                <a class="button" href=href>{tr("cook.back")}</a>
            </div>
        </section>
    }
}
