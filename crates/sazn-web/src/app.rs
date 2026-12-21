//! Routes and page composition.

use leptos::prelude::*;
use sazn_core::ids::RecipeId;
use sazn_core::num::CentiStars;
use sazn_proto::{
    Ingredient, RecipeDetail, RecipeSummary, Review, ReviewEligibility, ReviewSummary, Step,
};

use crate::cook::safety::CookSafety;
use crate::cook::session::CookSession;
use crate::i18n::{t_args, template, Locale};
use crate::screens::{
    CookModeScreen, LibraryScreen, PlansScreen, RecipeDetailScreen, ReviewScreen,
};
use crate::shell::NavItem;
use crate::state::ScreenState;

/// Data for one server-rendered page.
#[derive(Clone, Debug, PartialEq)]
pub enum PageData {
    /// Library screen.
    Library {
        /// Recipes available locally.
        recipes: Vec<RecipeSummary>,
        /// Current search query.
        query: String,
    },
    /// Recipe detail screen.
    Detail {
        /// The recipe, when loaded.
        detail: Option<RecipeDetail>,
        /// Servings selected by the user.
        servings: u32,
    },
    /// Review screen.
    Review {
        /// Recipe being reviewed.
        recipe_id: RecipeId,
        /// Title of the recipe.
        recipe_title: String,
        /// Server review eligibility, copied from `RecipeDetail::review`.
        eligibility: ReviewEligibility,
        /// Aggregate rating.
        summary: ReviewSummary,
        /// Published reviews.
        reviews: Vec<Review>,
        /// Rating preselected in the form.
        selected_rating: Option<CentiStars>,
    },
    /// Cook Mode: everything the always-on cooking screen renders.
    Cook {
        /// Live session: step, timers, text size, checklist, servings.
        session: CookSession,
        /// Steps of the recipe.
        steps: Vec<Step>,
        /// Ingredients of the recipe.
        ingredients: Vec<Ingredient>,
        /// Household safety shown by the persistent pill.
        safety: CookSafety,
        /// Wall clock at render, seconds since the Unix epoch.
        now_epoch_s: i64,
        /// Previously saved session, when the client found one.
        resumable: Option<CookSession>,
    },
    /// Plans and billing actions (never linked from Cook Mode, RS-24).
    Plans,
}

impl PageData {
    /// Review page for `detail`: the gate is the server's eligibility,
    /// copied verbatim, so the UI cannot guess it from local state.
    #[must_use]
    pub fn review(
        detail: &RecipeDetail,
        summary: ReviewSummary,
        reviews: Vec<Review>,
        selected_rating: Option<CentiStars>,
    ) -> Self {
        Self::Review {
            recipe_id: detail.summary.id,
            recipe_title: detail.summary.title.clone(),
            eligibility: detail.review.clone(),
            summary,
            reviews,
            selected_rating,
        }
    }

    /// Navigation entry this page belongs to, if any.
    #[must_use]
    pub fn nav(&self) -> Option<NavItem> {
        match self {
            Self::Library { .. } => Some(NavItem::Library),
            Self::Detail { .. } | Self::Review { .. } | Self::Cook { .. } | Self::Plans => None,
        }
    }

    /// Localized document title.
    #[must_use]
    pub fn title(&self, locale: Locale) -> String {
        match self {
            Self::Library { .. } => format!("{} · SAZN", template(locale, "library.title")),
            Self::Detail { detail, .. } => match detail {
                Some(detail) => format!("{} · SAZN", detail.summary.title),
                None => format!("{} · SAZN", template(locale, "detail.empty_title")),
            },
            Self::Review { recipe_title, .. } => format!(
                "{} · SAZN",
                t_args(locale, "review.title", &[("recipe", recipe_title)])
            ),
            Self::Cook { session, .. } => format!("{} · SAZN", session.recipe_title),
            Self::Plans => format!("{} · SAZN", template(locale, "plus.title")),
        }
    }
}

/// The screen for the current page.
#[component]
pub fn App(
    /// Page to render.
    page: PageData,
    /// Screen state.
    state: ScreenState,
) -> impl IntoView {
    match page {
        PageData::Library { recipes, query } => view! {
            <LibraryScreen state=state recipes=recipes query=query/>
        }
        .into_any(),
        PageData::Detail { detail, servings } => view! {
            <RecipeDetailScreen state=state detail=detail servings=servings/>
        }
        .into_any(),
        PageData::Review {
            recipe_id,
            recipe_title,
            eligibility,
            summary,
            reviews,
            selected_rating,
        } => view! {
            <ReviewScreen
                state=state
                recipe_id=recipe_id
                recipe_title=recipe_title
                eligibility=eligibility
                summary=summary
                reviews=reviews
                selected_rating=selected_rating
            />
        }
        .into_any(),
        PageData::Cook {
            session,
            steps,
            ingredients,
            safety,
            now_epoch_s,
            resumable,
        } => view! {
            <CookModeScreen
                state=state
                session=session
                steps=steps
                ingredients=ingredients
                safety=safety
                now_epoch_s=now_epoch_s
                resumable=resumable
            />
        }
        .into_any(),
        PageData::Plans => view! { <PlansScreen/> }.into_any(),
    }
}
