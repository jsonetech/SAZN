//! Content components: recipe cards, metadata, ingredients, steps, servings
//! and the two safety numbers kept apart.

use leptos::prelude::*;
use sazn_core::scale::{scale_ingredient, ScalingKind, ScalingWarning};
use sazn_proto::{
    Difficulty, HouseholdSafety, Ingredient, RecipeMetadata, RecipeSummary, SafetyStatus,
    ScalingHint, Step,
};

use crate::components::icon::{Icon, IconName};
use crate::format::{centi_stars, duration, scaled_quantity, temperature, with_unit};
use crate::i18n::{t_args, t_plural, template, use_locale, Locale};

/// One zero-pill metadata line: `45 min · Media · catalana · 4 raciones`.
#[must_use]
pub fn metadata_line(locale: Locale, metadata: &RecipeMetadata) -> String {
    let minutes = t_args(
        locale,
        "meta.minutes",
        &[("count", &metadata.total_minutes.to_string())],
    );
    let difficulty = template(locale, difficulty_key(metadata.difficulty));
    let servings = t_plural(locale, "meta.servings", metadata.servings);
    let mut parts: Vec<String> = vec![minutes, difficulty.to_string(), servings];
    if !metadata.cuisine.is_empty() {
        parts.insert(2, metadata.cuisine.clone());
    }
    parts.join(" · ")
}

/// i18n key of a difficulty rung.
fn difficulty_key(difficulty: Difficulty) -> &'static str {
    match difficulty {
        Difficulty::Easy => "difficulty.easy",
        Difficulty::Medium => "difficulty.medium",
        Difficulty::Hard => "difficulty.hard",
    }
}

/// Static metadata as one mono line with `·` separators. Never a row of pills.
#[component]
pub fn RecipeMetadataLine(
    /// Metadata to render.
    metadata: RecipeMetadata,
) -> impl IntoView {
    let locale = use_locale();
    let line = metadata_line(locale, &metadata);
    view! { <p class="zero-pill data-small">{line}</p> }
}

/// Card-sized recipe for the library.
#[component]
pub fn RecipeCard(
    /// Recipe shown on the card.
    recipe: RecipeSummary,
) -> impl IntoView {
    let locale = use_locale();
    let href = format!("/recipe/{}", recipe.id.0);
    let title_id = format!("recipe-title-{}", recipe.id.0);
    let labelled_by = title_id.clone();
    let metadata = metadata_line(locale, &recipe.metadata);
    let rating = recipe.rating.map(|rating| {
        let text = centi_stars(locale, rating);
        let aria = t_args(locale, "library.rating_label", &[("rating", &text)]);
        view! {
            <span class="recipe-card__rating data-small">
                <Icon name=IconName::Star/>
                <span aria-hidden="true">{text}</span>
                <span class="visually-hidden">{aria}</span>
            </span>
        }
    });
    let cooked = t_plural(locale, "library.card_cooked", recipe.vcr);
    view! {
        <article class="clay-panel recipe-card" aria-labelledby=labelled_by data-testid="recipe-card">
            <h2 class="recipe-card__title" id=title_id>
                <a class="recipe-title" href=href>{recipe.title}</a>
            </h2>
            <p class="zero-pill data-small">{metadata}</p>
            <p class="recipe-card__summary">{recipe.summary}</p>
            <div class="recipe-card__footer">
                {rating}
                <span class="recipe-card__cooked data-small">{cooked}</span>
            </div>
        </article>
    }
}

/// Maps the wire scaling hint onto the core scaling behavior.
fn scaling_kind(hint: ScalingHint) -> ScalingKind {
    match hint {
        ScalingHint::Linear => ScalingKind::Linear,
        ScalingHint::Seasoning => ScalingKind::Seasoning,
        ScalingHint::Fixed => ScalingKind::Fixed,
    }
}

/// i18n key of a scaling warning.
fn warning_key(warning: ScalingWarning) -> &'static str {
    match warning {
        ScalingWarning::NonLinearSeasoning => "ingredient.warning_seasoning",
        ScalingWarning::NonLinearProcess => "ingredient.warning_fixed",
        ScalingWarning::FractionalIndivisible => "ingredient.warning_pieces",
        _ => "ingredient.warning_unknown",
    }
}

/// Exact scaled amount of one ingredient, with the i18n key of any warning.
#[must_use]
pub fn scaled_amount(
    locale: Locale,
    ingredient: &Ingredient,
    original_servings: u32,
    servings: u32,
) -> (String, Option<&'static str>) {
    match scale_ingredient(
        ingredient.quantity,
        original_servings,
        servings,
        ingredient.culinary,
        scaling_kind(ingredient.scaling),
    ) {
        Ok(scaled) => (
            scaled_quantity(locale, scaled.quantity, ingredient.culinary),
            scaled.warning.map(warning_key),
        ),
        Err(_) => (
            with_unit(locale, ingredient.quantity, ingredient.culinary),
            Some("ingredient.scale_unavailable"),
        ),
    }
}

/// One ingredient with its exact scaled amount and any non-linear warning.
#[component]
pub fn IngredientRow(
    /// Ingredient to show.
    ingredient: Ingredient,
    /// Servings the stored quantity refers to.
    original_servings: u32,
    /// Servings to display.
    servings: u32,
) -> impl IntoView {
    let locale = use_locale();
    let (amount, warning) = scaled_amount(locale, &ingredient, original_servings, servings);
    let warning_view = warning.map(|key| {
        view! { <span class="ingredient-row__warning data-small">{template(locale, key)}</span> }
    });
    view! {
        <li class="ingredient-row" data-testid="ingredient-row">
            <span class="ingredient-row__amount data-readout">{amount}</span>
            <span class="ingredient-row__name">{ingredient.name}</span>
            {warning_view}
        </li>
    }
}

/// One preparation step with its optional timer and temperature.
#[component]
pub fn StepRow(
    /// 1-based step position.
    index: usize,
    /// Step content.
    step: Step,
) -> impl IntoView {
    let locale = use_locale();
    let number = t_args(
        locale,
        "step.number",
        &[("number", &index.saturating_add(1).to_string())],
    );
    let timer = step.timer.map(|timer| {
        let text = t_args(locale, "step.timer", &[("time", &duration(locale, timer))]);
        view! {
            <span class="step-row__timer data-small">
                <Icon name=IconName::Clock/>
                <span>{text}</span>
            </span>
        }
    });
    let temperature_view = step.temperature.map(|value| {
        let text = t_args(
            locale,
            "step.temperature",
            &[("temp", &temperature(locale, value))],
        );
        view! { <span class="step-row__temperature data-small">{text}</span> }
    });
    view! {
        <li class="step-row">
            <h3 class="step-row__number data-small">{number}</h3>
            <p class="step-row__text">{step.text}</p>
            <div class="step-row__data">{timer}{temperature_view}</div>
        </li>
    }
}

/// Servings control. Works without JavaScript: each button is a link that
/// carries the new servings in the query string.
#[component]
pub fn ServingsStepper(
    /// Recipe path used to build the links.
    recipe_href: String,
    /// Current servings.
    servings: u32,
    /// Minimum allowed.
    #[prop(default = 1)]
    min: u32,
    /// Maximum allowed.
    #[prop(default = 24)]
    max: u32,
) -> impl IntoView {
    let locale = use_locale();
    let decrease = servings.saturating_sub(1).max(min);
    let increase = servings.saturating_add(1).min(max);
    let value = t_plural(locale, "meta.servings", servings);
    // A control at its limit is not actionable: no href, and it says so.
    let decrease_href = (servings > min).then(|| format!("{recipe_href}?servings={decrease}"));
    let increase_href = (servings < max).then(|| format!("{recipe_href}?servings={increase}"));
    let decrease_disabled = decrease_href.is_none().then_some("true");
    let increase_disabled = increase_href.is_none().then_some("true");
    view! {
        <div class="servings" role="group" aria-label=template(locale, "detail.servings_label")>
            <a
                class="servings__button"
                href=decrease_href
                aria-label=template(locale, "detail.servings_decrease")
                aria-disabled=decrease_disabled
            >
                "-"
            </a>
            <output class="servings__value data-readout" aria-live="polite">
                {value}
            </output>
            <a
                class="servings__button"
                href=increase_href
                aria-label=template(locale, "detail.servings_increase")
                aria-disabled=increase_disabled
            >
                "+"
            </a>
        </div>
    }
}

/// The two safety numbers, never fused (RS-29): how many times the recipe was
/// really cooked (VCR) and how it evaluates for the viewing household now.
#[component]
pub fn SafetySnapshot(
    /// Verified cooks per recipe. Counts other households only.
    vcr: u32,
    /// Safety for the viewing household, evaluated with its own constraints.
    household: Option<HouseholdSafety>,
) -> impl IntoView {
    let locale = use_locale();
    let vcr_text = vcr.to_string();
    let vcr_aria = t_args(locale, "detail.vcr_aria", &[("count", &vcr_text)]);
    let household_view = match household {
        Some(household) => {
            let (status_key, status_class) = match household.status {
                SafetyStatus::Safe => ("household.safe", "safe"),
                SafetyStatus::Warning => ("household.warning", "warning"),
                SafetyStatus::Unknown => ("household.unknown", "unknown"),
            };
            let status_text = template(locale, status_key).to_string();
            let members = t_args(
                locale,
                "household.members",
                &[
                    ("safe", &household.safe_members.to_string()),
                    ("total", &household.total_members.to_string()),
                ],
            );
            let aria = t_args(
                locale,
                "household.aria",
                &[("status", &status_text), ("members", &members)],
            );
            Some(view! {
                <div class="safety-snapshot__item" data-testid="household-safety" role="group" aria-label=aria>
                    <dl class="safety-snapshot__terms">
                        <dt class="data-small">{template(locale, "detail.household_label")}</dt>
                        <dd class=format!("safety-snapshot__status data-readout safety-snapshot__status--{status_class}")>
                            {status_text}
                        </dd>
                        <dd class="data-small">{members}</dd>
                    </dl>
                </div>
            }.into_any())
        }
        None => Some(view! {
            <div class="safety-snapshot__item" data-testid="household-safety">
                <dl class="safety-snapshot__terms">
                    <dt class="data-small">{template(locale, "detail.household_label")}</dt>
                    <dd class="safety-snapshot__status data-readout">{template(locale, "household.unknown")}</dd>
                </dl>
            </div>
        }.into_any()),
    };
    view! {
        <div class="safety-snapshot">
            <div class="safety-snapshot__item" data-testid="vcr" role="group" aria-label=vcr_aria>
                <dl class="safety-snapshot__terms">
                    <dt class="data-small">{template(locale, "detail.vcr_label")}</dt>
                    <dd class="data-readout">{vcr_text}</dd>
                    <dd class="data-small">{template(locale, "detail.vcr_note")}</dd>
                </dl>
            </div>
            {household_view}
        </div>
    }
}
