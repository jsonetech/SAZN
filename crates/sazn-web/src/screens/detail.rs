//! Recipe detail screen: hero, safety, ingredients, steps and reviews.

use leptos::prelude::*;
use sazn_proto::{HouseholdSafety, RecipeDetail, SafetyEvaluation, VerdictFreshness};

use crate::components::icon::{Icon, IconName};
use crate::components::{
    EmptyState, ErrorState, IngredientRow, OfflineState, RecipeMetadataLine, RestrictedState,
    RtsBadge, SafetyBadge, SafetySeal, SafetySnapshot, ServingsStepper, Skeleton, SkeletonKind,
    StepRow,
};
use crate::format::centi_stars;
use crate::i18n::{t_args, t_plural, tr, use_locale, Locale};
use crate::state::ScreenState;

/// Recipe detail, covering all six UI states.
#[component]
pub fn RecipeDetailScreen(
    /// Screen state.
    state: ScreenState,
    /// Recipe detail, when available. Shown offline too.
    detail: Option<RecipeDetail>,
    /// Servings selected by the user.
    servings: u32,
) -> impl IntoView {
    let banner = match &state {
        ScreenState::Offline => Some(
            view! {
                <OfflineState
                    title=tr("detail.offline_title").to_string()
                    body=tr("detail.offline_body").to_string()
                />
            }
            .into_any(),
        ),
        ScreenState::Restricted { reset_hint } => Some(
            view! {
                <RestrictedState
                    title=tr("detail.restricted_title").to_string()
                    body=tr("detail.restricted_body").to_string()
                    reset_hint=reset_hint.clone()
                />
            }
            .into_any(),
        ),
        _ => None,
    };
    let main = match &state {
        ScreenState::Loading => view! {
            <div class="detail-loading" aria-busy="true" aria-label=tr("library.loading")>
                <Skeleton kind=SkeletonKind::Title/>
                <Skeleton kind=SkeletonKind::Text/>
                <Skeleton kind=SkeletonKind::Text/>
            </div>
        }
        .into_any(),
        ScreenState::Error => view! {
            <ErrorState
                title=tr("detail.error_title").to_string()
                body=tr("detail.error_body").to_string()
                retry_href="/"
            />
        }
        .into_any(),
        _ => match detail {
            Some(detail) => detail_content(detail, servings, use_locale()).into_any(),
            None => view! {
                <EmptyState
                    title=tr("detail.empty_title").to_string()
                    body=tr("detail.empty_body").to_string()
                    action_href="/"
                    action_label=tr("action.back_library").to_string()
                />
            }
            .into_any(),
        },
    };
    view! {
        <section class="screen detail" data-state=state.code()>
            {banner}
            {main}
        </section>
    }
}

/// Safety panel: snapshot of the two numbers, member badges, trust label and
/// seal. The seal only appears for a fresh, verified, all-safe evaluation.
fn safety_panel(
    vcr: u32,
    household: Option<HouseholdSafety>,
    evaluation: Option<&SafetyEvaluation>,
) -> impl IntoView {
    let snapshot = view! { <SafetySnapshot vcr=vcr household=household/> };
    let Some(evaluation) = evaluation else {
        return view! {
            <section class="detail-safety clay-panel" aria-labelledby="safety-title">
                <h2 id="safety-title" class="detail-safety__title">{tr("detail.safety_title")}</h2>
                {snapshot}
                <p class="data-small">{tr("detail.safety_missing")}</p>
            </section>
        }
        .into_any();
    };
    let freshness = evaluation.freshness;
    let badges = evaluation
        .by_member
        .iter()
        .map(|member| {
            view! {
                <SafetyBadge
                    member_alias=member.member_alias.clone()
                    verdict=member.clone()
                    freshness=freshness
                />
            }
        })
        .collect_view();
    let freshness_note = match freshness {
        VerdictFreshness::Fresh => None,
        VerdictFreshness::Stale => Some(tr("detail.safety_stale")),
        VerdictFreshness::EngineChanged => Some(tr("detail.safety_engine_changed")),
    }
    .map(|text| view! { <p class="detail-safety__freshness data-small" role="status">{text}</p> });
    let seal = (freshness == VerdictFreshness::Fresh && evaluation.allows_seal())
        .then(|| view! { <SafetySeal/> });
    view! {
        <section class="detail-safety clay-panel" aria-labelledby="safety-title" aria-live="polite">
            <h2 id="safety-title" class="detail-safety__title">{tr("detail.safety_title")}</h2>
            {snapshot}
            {seal}
            <div class="detail-safety__members">{badges}</div>
            <RtsBadge rts=evaluation.rts/>
            {freshness_note}
        </section>
    }
    .into_any()
}

/// Reviews summary with a link to the review screen.
///
/// The link is rendered only when the server says the account may review
/// ([`sazn_proto::ReviewEligibility`]): the client never guesses it.
fn reviews_section(
    locale: Locale,
    summary: sazn_proto::ReviewSummary,
    review_href: String,
    can_review: bool,
) -> impl IntoView {
    let aggregate = summary.average.map_or_else(
        || view! { <p class="data-small">{tr("detail.reviews_none")}</p> }.into_any(),
        |average| {
            let text = centi_stars(locale, average);
            let aria = t_args(locale, "library.rating_label", &[("rating", &text)]);
            view! {
                <p class="data-readout">
                    <Icon name=IconName::Star/>
                    <span aria-hidden="true">{text}</span>
                    <span class="visually-hidden">{aria}</span>
                    <span class="data-small">{t_plural(locale, "review.count", summary.count)}</span>
                </p>
            }
            .into_any()
        },
    );
    let write = can_review.then(|| {
        view! { <a class="button" href=review_href>{tr("detail.review")}</a> }
    });
    view! {
        <section class="detail-section" aria-labelledby="reviews-title">
            <h2 id="reviews-title" class="detail-section__title">{tr("detail.reviews")}</h2>
            {aggregate}
            {write}
        </section>
    }
}

/// Full content branch for a loaded recipe.
fn detail_content(detail: RecipeDetail, servings: u32, locale: Locale) -> impl IntoView {
    let RecipeDetail {
        summary,
        ingredients,
        steps,
        household,
        evaluation,
        reviews,
        review,
    } = detail;
    let original_servings = summary.metadata.servings;
    let recipe_href = format!("/recipe/{}", summary.id.0);
    let review_href = format!("/recipe/{}/review", summary.id.0);
    let cook_href = format!("/recipe/{}/cook", summary.id.0);
    let rating = summary.rating.map(|rating| {
        let text = centi_stars(locale, rating);
        let aria = t_args(locale, "library.rating_label", &[("rating", &text)]);
        view! {
            <p class="detail-hero__rating data-small">
                <Icon name=IconName::Star/>
                <span aria-hidden="true">{text}</span>
                <span class="visually-hidden">{aria}</span>
            </p>
        }
    });
    let ingredient_rows = ingredients
        .into_iter()
        .map(|ingredient| {
            view! {
                <IngredientRow
                    ingredient=ingredient
                    original_servings=original_servings
                    servings=servings
                />
            }
        })
        .collect_view();
    let step_rows = steps
        .into_iter()
        .enumerate()
        .map(|(index, step)| view! { <StepRow index=index step=step/> })
        .collect_view();
    let safety = safety_panel(summary.vcr, household, evaluation.as_ref());
    let reviews = reviews_section(locale, reviews, review_href.clone(), review.can_review);
    view! {
        <article class="detail-content">
            <header class="detail-hero clay-panel">
                <a class="back-link" href="/">
                    <Icon name=IconName::ChevronLeft/>
                    {tr("action.back_library")}
                </a>
                <h1 class="recipe-title detail-hero__title">{summary.title}</h1>
                <RecipeMetadataLine metadata=summary.metadata.clone()/>
                {rating}
                <p class="detail-hero__summary">{summary.summary}</p>
            </header>
            {safety}
            <section class="detail-section" aria-labelledby="ingredients-title">
                <h2 id="ingredients-title" class="detail-section__title">{tr("detail.ingredients")}</h2>
                <ServingsStepper
                    recipe_href=recipe_href
                    servings=servings
                    min=1
                    max=24
                />
                <ul class="ingredient-list">{ingredient_rows}</ul>
            </section>
            <section class="detail-section" aria-labelledby="steps-title">
                <h2 id="steps-title" class="detail-section__title">{tr("detail.steps")}</h2>
                <ol class="step-list">{step_rows}</ol>
            </section>
            <div class="detail-cta">
                <a class="button button--primary button--cook" href=cook_href>
                    <Icon name=IconName::Flame/>
                    {tr("detail.cook")}
                </a>
                <a class="button" href=review_href>{tr("detail.review")}</a>
            </div>
            {reviews}
        </article>
    }
}
