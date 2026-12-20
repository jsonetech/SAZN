//! Library screen: saved recipes with accent-insensitive search.

use leptos::prelude::*;
use sazn_proto::RecipeSummary;

use crate::components::icon::{Icon, IconName};
use crate::components::{
    EmptyState, ErrorState, OfflineState, RecipeCard, RestrictedState, Skeleton,
};
use crate::i18n::{t_args, t_plural, tr, use_locale, Locale};
use crate::state::ScreenState;

/// Whether a recipe matches a free-text query.
///
/// Both sides go through [`sazn_core::normalize::normalize`], so accents,
/// case and compatibility characters never matter: `"castanas"` finds
/// `"Sopa de castañas"`. Every whitespace-separated word must match.
#[must_use]
pub fn matches_query(recipe: &RecipeSummary, query: &str) -> bool {
    let needle = sazn_core::normalize::normalize(query);
    if needle.is_empty() {
        return true;
    }
    let haystack = sazn_core::normalize::normalize(&format!(
        "{} {} {}",
        recipe.title, recipe.summary, recipe.metadata.cuisine
    ));
    needle
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

/// Search form for the library.
fn search_form(query: String) -> impl IntoView {
    view! {
        <form class="library-search" method="get" role="search" aria-label=tr("library.search_label")>
            <label class="library-search__field">
                <span class="visually-hidden">{tr("library.search_label")}</span>
                <Icon name=IconName::Search/>
                <input
                    class="library-search__input"
                    type="search"
                    name="q"
                    value=query
                    placeholder=tr("library.search_placeholder")
                />
            </label>
            <button type="submit" class="button">{tr("library.search_label")}</button>
        </form>
    }
}

/// Recipe grid, labelled for assistive tech.
fn recipe_grid(recipes: &[RecipeSummary]) -> impl IntoView {
    let items: Vec<_> = recipes
        .iter()
        .map(|recipe| {
            view! {
                <li class="library-grid__item">
                    <RecipeCard recipe=recipe.clone()/>
                </li>
            }
        })
        .collect();
    let items = (!items.is_empty()).then_some(items);
    view! {
        <ul class="library-grid" aria-label=tr("library.title")>
            {items}
        </ul>
    }
}

/// Empty library with its import action.
fn empty_library() -> impl IntoView {
    view! {
        <EmptyState
            title=tr("library.empty_title").to_string()
            body=tr("library.empty_body").to_string()
            action_href="/import"
            action_label=tr("library.empty_action").to_string()
        />
    }
}

/// Body of the screen for one state.
fn state_content(
    locale: Locale,
    state: &ScreenState,
    recipes: &[RecipeSummary],
    filtered: &[RecipeSummary],
    query: &str,
) -> AnyView {
    let cached = (!filtered.is_empty()).then(|| recipe_grid(filtered));
    match state {
        ScreenState::Loading => view! {
            <div class="library-grid" aria-busy="true" aria-label=tr("library.loading")>
                {(0..6).map(|_| view! { <Skeleton/> }).collect_view()}
            </div>
        }
        .into_any(),
        ScreenState::Empty => empty_library().into_any(),
        ScreenState::Error => view! {
            <ErrorState
                title=tr("library.error_title").to_string()
                body=tr("library.error_body").to_string()
                retry_href="/"
            />
        }
        .into_any(),
        ScreenState::Offline => view! {
            <OfflineState
                title=tr("library.offline_title").to_string()
                body=tr("library.offline_body").to_string()
            />
            {cached}
        }
        .into_any(),
        ScreenState::Restricted { reset_hint } => view! {
            <RestrictedState
                title=tr("library.restricted_title").to_string()
                body=tr("library.restricted_body").to_string()
                reset_hint=reset_hint.clone()
                action_href="/plans"
                action_label=tr("library.restricted_action").to_string()
            />
            {cached}
        }
        .into_any(),
        ScreenState::Content if recipes.is_empty() => empty_library().into_any(),
        ScreenState::Content if filtered.is_empty() => view! {
            <EmptyState
                title=t_args(locale, "library.no_results_title", &[("query", query)])
                body=tr("library.no_results_body").to_string()
            />
        }
        .into_any(),
        ScreenState::Content => {
            let count = u32::try_from(filtered.len()).unwrap_or(u32::MAX);
            view! {
                <p class="library__count data-small" aria-live="polite">
                    {t_plural(locale, "library.count", count)}
                </p>
                {recipe_grid(filtered)}
            }
            .into_any()
        }
    }
}

/// The library, covering all six UI states.
#[component]
pub fn LibraryScreen(
    /// Screen state.
    state: ScreenState,
    /// Recipes in the local library. Shown even offline or restricted.
    recipes: Vec<RecipeSummary>,
    /// Current search query.
    query: String,
) -> impl IntoView {
    let locale = use_locale();
    let filtered: Vec<RecipeSummary> = recipes
        .iter()
        .filter(|recipe| matches_query(recipe, &query))
        .cloned()
        .collect();
    let show_search = state.shows_cached_content() || state == ScreenState::Empty;
    let search = show_search.then(|| search_form(query.clone()));
    let content = state_content(locale, &state, &recipes, &filtered, &query);
    view! {
        <section class="screen library" data-state=state.code() aria-labelledby="library-title">
            <h1 id="library-title" class="recipe-title">{tr("library.title")}</h1>
            {search}
            {content}
        </section>
    }
}
