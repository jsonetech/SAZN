//! SSR tests for the shell and the four screens.
//!
//! They assert rendered markup: localized strings in es/ca/en, the six UI
//! states, and the ARIA semantics axe would check (roles, names, labels).

use leptos::prelude::*;
use sazn_core::ids::RecipeId;
use sazn_core::num::{CentiStars, ConfidenceBp, Seconds};
use sazn_core::quantity::Culinary;
use sazn_core::quantity::Quantity;
use sazn_proto::{
    Difficulty, HouseholdSafety, Ingredient, MemberVerdict, RecipeDetail, RecipeMetadata,
    RecipeSummary, Review, ReviewSummary, RtsLabel, SafetyEvaluation, SafetyReason,
    SafetyReasonCode, SafetyStatus, ScalingHint, Step, VerdictFreshness,
};

use sazn_web::app::PageData;
use sazn_web::i18n::Locale;
use sazn_web::screens::{LibraryScreen, RecipeDetailScreen, ReviewScreen};
use sazn_web::ssr::render_page;
use sazn_web::state::ScreenState;
use sazn_web::theme::Theme;

const ALL_STATES: [fn() -> ScreenState; 6] = [
    || ScreenState::Loading,
    || ScreenState::Empty,
    || ScreenState::Content,
    || ScreenState::Error,
    || ScreenState::Offline,
    || ScreenState::Restricted {
        reset_hint: Some("en 2 horas".to_string()),
    },
];

const ALL_LOCALES: [Locale; 3] = [Locale::Es, Locale::Ca, Locale::En];

/// A valid rating, or zero when the value is out of range (it never is).
fn rating(value: u16) -> CentiStars {
    match CentiStars::new(value) {
        Ok(rating) => rating,
        Err(_) => match CentiStars::new(0) {
            Ok(zero) => zero,
            Err(_) => unreachable!("0 is a valid rating"),
        },
    }
}

fn render<F, V>(locale: Locale, build: F) -> String
where
    F: FnOnce() -> V,
    V: IntoView + 'static,
{
    Owner::new().with(|| {
        provide_context(locale);
        build().into_any().to_html()
    })
}

fn sample_recipe(id: u64, title: &str, cuisine: &str) -> RecipeSummary {
    RecipeSummary {
        id: RecipeId(id),
        title: title.to_string(),
        summary: "Una receta de casa".to_string(),
        metadata: RecipeMetadata {
            total_minutes: 45,
            difficulty: Difficulty::Medium,
            cuisine: cuisine.to_string(),
            servings: 4,
        },
        vcr: 20,
        rating: CentiStars::new(420).ok(),
    }
}

fn sample_detail(status: SafetyStatus, rts: RtsLabel, freshness: VerdictFreshness) -> RecipeDetail {
    RecipeDetail {
        summary: sample_recipe(1, "Crema catalana", "catalana"),
        ingredients: vec![
            Ingredient {
                name: "Leche".to_string(),
                quantity: Quantity::whole(500),
                culinary: Culinary::Millilitres,
                scaling: ScalingHint::Linear,
            },
            Ingredient {
                name: "Sal".to_string(),
                quantity: Quantity::whole(2),
                culinary: Culinary::Grams,
                scaling: ScalingHint::Seasoning,
            },
        ],
        steps: vec![Step {
            text: "Infusionar la leche".to_string(),
            timer: Some(Seconds::new(300)),
            temperature: None,
        }],
        household: Some(HouseholdSafety {
            status,
            safe_members: 2,
            total_members: 3,
        }),
        evaluation: Some(SafetyEvaluation {
            by_member: vec![MemberVerdict {
                member_alias: "Ana".to_string(),
                status,
                confidence_bp: ConfidenceBp::CERTAIN,
                reasons: vec![SafetyReason::with_allergen(
                    SafetyReasonCode::AllergenPresent,
                    "milk",
                )],
            }],
            rts,
            freshness,
            evaluated_at_epoch_s: 1_700_000_000,
            engine_version: "1.0.0".to_string(),
        }),
        reviews: ReviewSummary {
            average: CentiStars::new(450).ok(),
            count: 2,
        },
    }
}

#[test]
fn library_covers_six_states_in_three_locales() {
    for locale in ALL_LOCALES {
        for state in ALL_STATES.map(|make| make()) {
            let html = render(locale, || {
                view! {
                    <LibraryScreen
                        state=state.clone()
                        recipes=vec![sample_recipe(1, "Sopa de castañas", "catalana")]
                        query="castanas".to_string()
                    />
                }
            });
            assert!(
                html.contains(&format!("data-state=\"{}\"", state.code())),
                "{locale:?}/{state:?}: {html}"
            );
        }
    }
}

#[test]
fn library_search_is_accent_insensitive() {
    let recipe = sample_recipe(1, "Sopa de castañas", "catalana");
    for query in [
        "castanas",
        "CASTAÑAS",
        "Castañas",
        "sopa",
        "castañas catalana",
    ] {
        assert!(
            sazn_web::screens::matches_query(&recipe, query),
            "query {query} must match"
        );
    }
    for query in ["gazpacho", "sopa gazpacho"] {
        assert!(!sazn_web::screens::matches_query(&recipe, query));
    }
}

#[test]
fn library_empty_and_offline_keep_their_promises() {
    let empty = render(Locale::Es, || {
        view! { <LibraryScreen state=ScreenState::Empty recipes=vec![] query=String::new()/> }
    });
    assert!(empty.contains("Todavía no hay recetas"), "{empty}");
    assert!(empty.contains("Pega un enlace"), "{empty}");

    let offline = render(Locale::Es, || {
        view! {
            <LibraryScreen
                state=ScreenState::Offline
                recipes=vec![sample_recipe(1, "Sopa", "catalana")]
                query=String::new()
            />
        }
    });
    assert!(offline.contains("Sin conexión"), "{offline}");
    assert!(
        offline.contains("Sopa"),
        "cached recipes stay visible: {offline}"
    );
    assert!(offline.contains("aria-label=\"Biblioteca\""), "{offline}");

    let ca = render(Locale::Ca, || {
        view! { <LibraryScreen state=ScreenState::Offline recipes=vec![] query=String::new()/> }
    });
    assert!(ca.contains("Sense connexió"), "{ca}");
    let en = render(Locale::En, || {
        view! { <LibraryScreen state=ScreenState::Offline recipes=vec![] query=String::new()/> }
    });
    assert!(en.contains("You are offline"), "{en}");
}

#[test]
fn library_restricted_never_hides_saved_recipes() {
    let html = render(Locale::Es, || {
        view! {
            <LibraryScreen
                state=ScreenState::Restricted { reset_hint: Some("en 2 horas".to_string()) }
                recipes=vec![sample_recipe(7, "Pa amb tomàquet", "catalana")]
                query=String::new()
            />
        }
    });
    assert!(html.contains("Límite de importaciones alcanzado"), "{html}");
    assert!(html.contains("en 2 horas"), "{html}");
    assert!(html.contains("Pa amb tomàquet"), "{html}");
}

#[test]
fn library_cards_expose_metadata_as_one_line() {
    let html = render(Locale::Es, || {
        view! {
            <LibraryScreen
                state=ScreenState::Content
                recipes=vec![sample_recipe(1, "Sopa de castañas", "catalana")]
                query=String::new()
            />
        }
    });
    assert!(
        html.contains("45 min · Media · catalana · 4 raciones"),
        "{html}"
    );
    assert!(html.contains("Cocinada 20 veces"), "{html}");
    assert!(html.contains("href=\"/recipe/1\""), "{html}");
}

#[test]
fn detail_covers_six_states_in_three_locales() {
    for locale in ALL_LOCALES {
        for state in ALL_STATES.map(|make| make()) {
            let html = render(locale, || {
                view! {
                    <RecipeDetailScreen
                        state=state.clone()
                        detail=Some(sample_detail(
                            SafetyStatus::Warning,
                            RtsLabel::Review,
                            VerdictFreshness::Fresh,
                        ))
                        servings=4
                    />
                }
            });
            assert!(
                html.contains(&format!("data-state=\"{}\"", state.code())),
                "{locale:?}/{state:?}: {html}"
            );
        }
    }
}

#[test]
fn detail_shows_vcr_and_household_safety_as_two_separate_numbers() {
    let html = render(Locale::Es, || {
        view! {
            <RecipeDetailScreen
                state=ScreenState::Content
                detail=Some(sample_detail(
                    SafetyStatus::Warning,
                    RtsLabel::Review,
                    VerdictFreshness::Fresh,
                ))
                servings=4
            />
        }
    });
    assert!(html.contains("data-testid=\"vcr\""), "{html}");
    assert!(html.contains("data-testid=\"household-safety\""), "{html}");
    assert!(
        html.contains("Cocinada 20 veces por otros hogares"),
        "{html}"
    );
    assert!(html.contains("No segura para tu hogar"), "{html}");
}

#[test]
fn detail_safety_badge_is_never_color_only() {
    let html = render(Locale::Es, || {
        view! {
            <RecipeDetailScreen
                state=ScreenState::Content
                detail=Some(sample_detail(
                    SafetyStatus::Warning,
                    RtsLabel::Review,
                    VerdictFreshness::Fresh,
                ))
                servings=4
            />
        }
    });
    assert!(html.contains("role=\"img\""), "{html}");
    assert!(
        html.contains("aria-label=\"Ana tiene una alergia"),
        "{html}"
    );
    assert!(html.contains("No apta para Ana"), "{html}");
    assert!(html.contains("<svg"), "icon accompanies the color: {html}");
}

#[test]
fn detail_seal_only_for_fresh_verified_all_safe() {
    let sealed = render(Locale::Es, || {
        view! {
            <RecipeDetailScreen
                state=ScreenState::Content
                detail=Some(sample_detail(
                    SafetyStatus::Safe,
                    RtsLabel::Verified,
                    VerdictFreshness::Fresh,
                ))
                servings=4
            />
        }
    });
    assert!(sealed.contains("data-testid=\"safety-seal\""), "{sealed}");
    assert!(sealed.contains("Verificado por SAZN"), "{sealed}");

    let stale = render(Locale::Es, || {
        view! {
            <RecipeDetailScreen
                state=ScreenState::Content
                detail=Some(sample_detail(
                    SafetyStatus::Safe,
                    RtsLabel::Verified,
                    VerdictFreshness::Stale,
                ))
                servings=4
            />
        }
    });
    assert!(!stale.contains("data-testid=\"safety-seal\""), "{stale}");
    assert!(stale.contains("Sin verificar para Ana"), "{stale}");

    let unknown = render(Locale::Es, || {
        view! {
            <RecipeDetailScreen
                state=ScreenState::Content
                detail=Some(sample_detail(
                    SafetyStatus::Unknown,
                    RtsLabel::Verified,
                    VerdictFreshness::Fresh,
                ))
                servings=4
            />
        }
    });
    assert!(
        !unknown.contains("data-testid=\"safety-seal\""),
        "{unknown}"
    );
}

#[test]
fn detail_scales_ingredients_and_warns_on_seasoning() {
    let html = render(Locale::Es, || {
        view! {
            <RecipeDetailScreen
                state=ScreenState::Content
                detail=Some(sample_detail(
                    SafetyStatus::Safe,
                    RtsLabel::Verified,
                    VerdictFreshness::Fresh,
                ))
                servings=8
            />
        }
    });
    assert!(html.contains("1000 ml"), "{html}");
    assert!(html.contains("La sazón no escala igual"), "{html}");
    assert!(html.contains("8 raciones"), "{html}");
    assert!(html.contains("?servings=9"), "{html}");
}

#[test]
fn detail_metadata_line_is_in_the_document_language() {
    let ca = render(Locale::Ca, || {
        view! {
            <RecipeDetailScreen
                state=ScreenState::Content
                detail=Some(sample_detail(
                    SafetyStatus::Safe,
                    RtsLabel::Verified,
                    VerdictFreshness::Fresh,
                ))
                servings=4
            />
        }
    });
    assert!(
        ca.contains("45 min · Mitjana · catalana · 4 racions"),
        "{ca}"
    );
}

#[test]
fn review_covers_six_states_in_three_locales() {
    let reviews = vec![Review {
        author_alias: "Luis".to_string(),
        rating: rating(400),
        text: "Quedó genial".to_string(),
        cooked_at_epoch_s: 1_700_000_000,
    }];
    for locale in ALL_LOCALES {
        for state in ALL_STATES.map(|make| make()) {
            let html = render(locale, || {
                view! {
                    <ReviewScreen
                        state=state.clone()
                        recipe_id=RecipeId(1)
                        recipe_title="Crema catalana".to_string()
                        can_review=true
                        summary=ReviewSummary { average: CentiStars::new(400).ok(), count: 1 }
                        reviews=reviews.clone()
                        selected_rating=None
                    />
                }
            });
            assert!(
                html.contains(&format!("data-state=\"{}\"", state.code())),
                "{locale:?}/{state:?}: {html}"
            );
        }
    }
}

#[test]
fn review_form_works_without_javascript_and_requires_a_cook() {
    let form = render(Locale::Es, || {
        view! {
            <ReviewScreen
                state=ScreenState::Content
                recipe_id=RecipeId(1)
                recipe_title="Crema catalana".to_string()
                can_review=true
                summary=ReviewSummary { average: None, count: 0 }
                reviews=vec![]
                selected_rating=None
            />
        }
    });
    assert!(form.contains("method=\"post\""), "{form}");
    assert!(form.contains("action=\"/api/reviews\""), "{form}");
    assert!(form.contains("type=\"radio\""), "{form}");
    assert!(form.contains("aria-label=\"1 de 5 estrellas\""), "{form}");

    let blocked = render(Locale::Es, || {
        view! {
            <ReviewScreen
                state=ScreenState::Content
                recipe_id=RecipeId(1)
                recipe_title="Crema catalana".to_string()
                can_review=false
                summary=ReviewSummary { average: None, count: 0 }
                reviews=vec![]
                selected_rating=None
            />
        }
    });
    assert!(
        blocked.contains("data-testid=\"review-requires-cook\""),
        "{blocked}"
    );
    assert!(!blocked.contains("<form"), "{blocked}");
}

#[test]
fn full_documents_render_every_route_in_three_locales() {
    let pages = [
        PageData::Library {
            recipes: vec![sample_recipe(1, "Sopa de castañas", "catalana")],
            query: String::new(),
        },
        PageData::Detail {
            detail: Some(sample_detail(
                SafetyStatus::Safe,
                RtsLabel::Verified,
                VerdictFreshness::Fresh,
            )),
            servings: 4,
        },
        PageData::Review {
            recipe_id: RecipeId(1),
            recipe_title: "Crema catalana".to_string(),
            can_review: true,
            summary: ReviewSummary {
                average: CentiStars::new(450).ok(),
                count: 2,
            },
            reviews: vec![],
            selected_rating: None,
        },
        PageData::Cook {
            recipe_id: RecipeId(1),
            recipe_title: "Crema catalana".to_string(),
        },
    ];
    for locale in ALL_LOCALES {
        for page in &pages {
            let html = render_page(page.clone(), ScreenState::Content, locale, Theme::Light);
            assert!(html.starts_with("<!DOCTYPE html>"), "{html}");
            assert!(
                html.contains(&format!("lang=\"{}\"", locale.code())),
                "{html}"
            );
            assert!(html.contains("<main id=\"main\""), "{html}");
            assert!(html.contains("data-theme=\"light\""), "{html}");
        }
    }
}

#[test]
fn cook_route_is_only_a_stub() {
    let html = render_page(
        PageData::Cook {
            recipe_id: RecipeId(1),
            recipe_title: "Crema catalana".to_string(),
        },
        ScreenState::Content,
        Locale::Es,
        Theme::Dark,
    );
    assert!(html.contains("Cook Mode no está disponible"), "{html}");
    assert!(html.contains("data-theme=\"dark\""), "{html}");
}

#[test]
fn theme_switcher_offers_the_three_themes() {
    let html = render_page(
        PageData::Library {
            recipes: vec![],
            query: String::new(),
        },
        ScreenState::Empty,
        Locale::Es,
        Theme::HighContrast,
    );
    for attr in ["light", "dark", "hc"] {
        assert!(html.contains(&format!("?theme={attr}")), "{html}");
    }
    assert!(html.contains("data-theme=\"hc\""), "{html}");
}
