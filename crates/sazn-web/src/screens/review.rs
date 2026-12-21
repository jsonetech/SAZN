//! Review screen: write a review and read the published ones.

use leptos::prelude::*;
use sazn_core::ids::RecipeId;
use sazn_core::num::CentiStars;
use sazn_proto::{Review, ReviewEligibility, ReviewSummary};

use crate::components::icon::{Icon, IconName};
use crate::components::{
    ErrorState, OfflineState, RestrictedState, ReviewList, ReviewPane, Skeleton, SkeletonKind,
};
use crate::i18n::{t_args, tr, use_locale};
use crate::state::ScreenState;

/// Review screen, covering all six UI states.
#[component]
pub fn ReviewScreen(
    /// Screen state.
    state: ScreenState,
    /// Recipe being reviewed.
    recipe_id: RecipeId,
    /// Title of the recipe.
    recipe_title: String,
    /// Server review eligibility (`RecipeDetail::review`).
    eligibility: ReviewEligibility,
    /// Local cooking progress, display only: it can never enable the form.
    #[prop(default = false)]
    local_progress_hint: bool,
    /// Aggregate rating.
    summary: ReviewSummary,
    /// Published reviews.
    reviews: Vec<Review>,
    /// Rating preselected in the form.
    selected_rating: Option<CentiStars>,
) -> impl IntoView {
    let locale = use_locale();
    let recipe_href = format!("/recipe/{}", recipe_id.0);
    let heading = t_args(locale, "review.title", &[("recipe", &recipe_title)]);
    let list = || view! { <ReviewList summary=summary reviews=reviews.clone()/> };
    let pane = || {
        view! {
            <ReviewPane
                eligibility=eligibility.clone()
                local_progress_hint=local_progress_hint
                selected=selected_rating
            />
        }
    };
    let content = match &state {
        ScreenState::Loading => view! {
            <div class="review-loading" aria-busy="true" aria-label=tr("review.loading")>
                <Skeleton kind=SkeletonKind::Title/>
                <Skeleton kind=SkeletonKind::Text/>
            </div>
        }
        .into_any(),
        ScreenState::Error => view! {
            <ErrorState
                title=tr("review.error_title").to_string()
                body=tr("review.error_body").to_string()
                retry_href=recipe_href.clone()
            />
        }
        .into_any(),
        ScreenState::Offline => view! {
            <OfflineState
                title=tr("review.offline_title").to_string()
                body=tr("review.offline_body").to_string()
            />
            {list()}
        }
        .into_any(),
        ScreenState::Restricted { reset_hint } => view! {
            <RestrictedState
                title=tr("review.restricted_title").to_string()
                body=tr("review.restricted_body").to_string()
                reset_hint=reset_hint.clone()
            />
            {list()}
        }
        .into_any(),
        ScreenState::Empty | ScreenState::Content => view! {
            {pane()}
            {list()}
        }
        .into_any(),
    };
    view! {
        <section class="screen review" data-state=state.code() aria-labelledby="review-title">
            <a class="back-link" href=recipe_href>
                <Icon name=IconName::ChevronLeft/>
                {tr("action.back_recipe")}
            </a>
            <h1 id="review-title" class="recipe-title">{heading}</h1>
            {content}
        </section>
    }
}
