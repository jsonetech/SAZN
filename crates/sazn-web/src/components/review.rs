//! Review components: the write pane and the published list.

use leptos::prelude::*;
use sazn_core::num::CentiStars;
use sazn_proto::{Review, ReviewDraft, ReviewEligibility, ReviewSummary};

use crate::components::icon::{Icon, IconName};
use crate::components::states::EmptyState;
use crate::format::centi_stars;
use crate::i18n::{t_args, t_plural, tr, use_locale};

/// Rating input and review text.
///
/// The form posts to `POST /api/reviews` without JavaScript (the route
/// requires the session bearer, which a plain form cannot send yet) and
/// Leptos enhances it when hydrated.
///
/// The gate is [`ReviewEligibility::can_review`], a server-owned value: a
/// local cooking progress is rendered as a hint only and never enables the
/// form.
#[component]
pub fn ReviewPane(
    /// Server review eligibility, from `RecipeDetail::review`.
    eligibility: ReviewEligibility,
    /// Local cooking progress, display only: it can never enable the form.
    #[prop(default = false)]
    local_progress_hint: bool,
    /// Rating already selected, if any.
    #[prop(default = None)]
    selected: Option<CentiStars>,
) -> impl IntoView {
    let hint = local_progress_hint.then(|| {
        view! {
            <p class="review-pane__hint data-small" data-testid="review-local-hint">
                {tr("review.local_progress_hint")}
            </p>
        }
    });
    if !eligibility.can_review {
        return view! {
            {hint}
            <p class="review-pane__requires" role="status" data-testid="review-requires-cook">
                {tr("review.requires_cook")}
            </p>
        }
        .into_any();
    }
    let selected_value = selected.map_or(0, CentiStars::value);
    let stars = (1_u16..=5).map(|stars| {
        let value = stars * 100;
        let aria = t_args(
            use_locale(),
            "review.rating_stars",
            &[("stars", &stars.to_string())],
        );
        let glyphs = "★".repeat(usize::from(stars));
        view! {
            <label class="review-pane__star">
                <input
                    type="radio"
                    name="rating"
                    value=value.to_string()
                    aria-label=aria
                    checked=selected_value == value
                    // The group is required: one radio carries it for all.
                    required=stars == 1
                />
                <span aria-hidden="true">{glyphs}</span>
            </label>
        }
    });
    view! {
        {hint}
        <form
            class="clay-panel review-pane"
            method="post"
            action="/api/reviews"
            aria-labelledby="review-pane-title"
            data-testid="review-pane"
        >
            <h2 id="review-pane-title" class="review-pane__title">{tr("review.rating_label")}</h2>
            // The server reference of the recipe: the only identity the review
            // endpoint can match against a Verified Cook.
            <input type="hidden" name="recipe_id" value=eligibility.recipe_ref/>
            <fieldset class="review-pane__rating">
                <legend class="visually-hidden">{tr("review.rating_label")}</legend>
                {stars.collect_view()}
            </fieldset>
            <label class="review-pane__label">
                {tr("review.text_label")}
                <textarea
                    class="review-pane__text"
                    name="text"
                    rows="4"
                    maxlength=ReviewDraft::MAX_TEXT_BYTES.to_string()
                    aria-describedby="review-text-hint"
                ></textarea>
            </label>
            <p id="review-text-hint" class="review-pane__hint data-small">
                {tr("review.text_hint")}
            </p>
            <button type="submit" class="button button--primary">{tr("review.submit")}</button>
        </form>
    }
    .into_any()
}

/// Aggregate rating and published reviews.
#[component]
pub fn ReviewList(
    /// Aggregate rating.
    summary: ReviewSummary,
    /// Published reviews.
    reviews: Vec<Review>,
) -> impl IntoView {
    let locale = use_locale();
    let heading = tr("detail.reviews");
    let aggregate = summary.average.map(|average| {
        let text = centi_stars(locale, average);
        let aria = t_args(locale, "library.rating_label", &[("rating", &text)]);
        view! {
            <p class="review-list__aggregate data-readout">
                <Icon name=IconName::Star/>
                <span aria-hidden="true">{text}</span>
                <span class="visually-hidden">{aria}</span>
                <span class="data-small">{t_plural(locale, "review.count", summary.count)}</span>
            </p>
        }
    });
    let items: Vec<_> = reviews
        .into_iter()
        .map(|review| {
            let rating = centi_stars(locale, review.rating);
            let rating_aria = t_args(locale, "review.item_rating", &[("rating", &rating)]);
            view! {
                <li class="clay-panel review-list__item">
                    <p class="review-list__author data-small">{review.author_alias}</p>
                    <p class="review-list__rating data-small">
                        <Icon name=IconName::Star/>
                        <span aria-hidden="true">{rating}</span>
                        <span class="visually-hidden">{rating_aria}</span>
                    </p>
                    <p class="review-list__text">{review.text}</p>
                </li>
            }
        })
        .collect();
    let empty = items.is_empty().then(|| {
        view! {
            <EmptyState
                title=tr("review.empty_title").to_string()
                body=tr("review.empty_body").to_string()
            />
        }
    });
    view! {
        <section class="review-list" aria-label=heading data-testid="review-list">
            {aggregate}
            <ul class="review-list__items">{items}</ul>
            {empty}
        </section>
    }
}
