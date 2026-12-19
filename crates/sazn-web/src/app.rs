//! Routes and page composition.

use leptos::prelude::*;
use sazn_core::ids::RecipeId;
use sazn_core::num::CentiStars;
use sazn_proto::{RecipeDetail, RecipeSummary, Review, ReviewSummary};

use crate::i18n::{t_args, template, Locale};
use crate::screens::{CookModeStub, LibraryScreen, RecipeDetailScreen, ReviewScreen};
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
        /// Whether the household has a verified cook for it.
        can_review: bool,
        /// Aggregate rating.
        summary: ReviewSummary,
        /// Published reviews.
        reviews: Vec<Review>,
        /// Rating preselected in the form.
        selected_rating: Option<CentiStars>,
    },
    /// Cook Mode placeholder; its screen is R11.
    Cook {
        /// Recipe that would be cooked.
        recipe_id: RecipeId,
        /// Title of the recipe.
        recipe_title: String,
    },
}

impl PageData {
    /// Navigation entry this page belongs to, if any.
    #[must_use]
    pub fn nav(&self) -> Option<NavItem> {
        match self {
            Self::Library { .. } => Some(NavItem::Library),
            Self::Detail { .. } | Self::Review { .. } | Self::Cook { .. } => None,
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
            Self::Cook { recipe_title, .. } => format!("{recipe_title} · SAZN"),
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
            can_review,
            summary,
            reviews,
            selected_rating,
        } => view! {
            <ReviewScreen
                state=state
                recipe_id=recipe_id
                recipe_title=recipe_title
                can_review=can_review
                summary=summary
                reviews=reviews
                selected_rating=selected_rating
            />
        }
        .into_any(),
        PageData::Cook {
            recipe_id,
            recipe_title,
        } => view! { <CookModeStub recipe_id=recipe_id recipe_title=recipe_title/> }.into_any(),
    }
}
