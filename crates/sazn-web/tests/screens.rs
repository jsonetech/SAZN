//! SSR tests for the shell and the four screens.
//!
//! They assert rendered markup: localized strings in es/ca/en, the six UI
//! states, and the ARIA semantics axe would check (roles, names, labels).

use std::sync::Arc;

use leptos::prelude::*;
use sazn_client::store::MemoryVerdictStore;
use sazn_client::verdict::VerdictVerifier;
use sazn_core::ids::RecipeId;
use sazn_core::num::{CentiStars, ConfidenceBp, Seconds};
use sazn_core::quantity::Culinary;
use sazn_core::quantity::Quantity;
use sazn_proto::{
    Difficulty, HouseholdSafety, Ingredient, MemberVerdict, RecipeDetail, RecipeMetadata,
    RecipeSummary, Review, ReviewEligibility, ReviewSummary, RtsLabel, SafetyEvaluation,
    SafetyReason, SafetyReasonCode, SafetyStatus, ScalingHint, Step, VerdictFreshness,
};

use sazn_web::app::PageData;
use sazn_web::components::{SpeakStepButton, VoiceCommandBar};
use sazn_web::cook::{CookSafety, CookSession, OfflineSafety, SpeakState, VoiceBarState};
use sazn_web::i18n::Locale;
use sazn_web::screens::{CookModeScreen, LibraryScreen, RecipeDetailScreen, ReviewScreen};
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

/// Steps of the sample cook: two timed, one plain, so the session seeds three
/// concurrent timers (R11 acceptance: three at once).
fn cook_steps() -> Vec<Step> {
    vec![
        Step {
            text: "Sofríe la cebolla".to_string(),
            timer: Some(Seconds::new(300)),
            temperature: None,
        },
        Step {
            text: "Cuece a fuego lento".to_string(),
            timer: Some(Seconds::new(600)),
            temperature: None,
        },
        Step {
            text: "Reduce la salsa".to_string(),
            timer: Some(Seconds::new(90)),
            temperature: None,
        },
    ]
}

fn cook_ingredients() -> Vec<Ingredient> {
    vec![Ingredient {
        name: "Leche".to_string(),
        quantity: Quantity::whole(500),
        culinary: Culinary::Millilitres,
        scaling: ScalingHint::Linear,
    }]
}

fn cook_session() -> CookSession {
    CookSession::start(
        RecipeId(1),
        "Crema catalana".to_string(),
        4,
        &cook_steps(),
        1,
        1_700_000_000,
    )
}

fn cook_safety() -> CookSafety {
    let household = HouseholdSafety {
        status: SafetyStatus::Warning,
        safe_members: 2,
        total_members: 3,
    };
    let evaluation = SafetyEvaluation {
        by_member: vec![MemberVerdict {
            member_alias: "Ana".to_string(),
            member_ref: Some([1; 32]),
            status: SafetyStatus::Warning,
            confidence_bp: ConfidenceBp::CERTAIN,
            reasons: vec![SafetyReason::with_allergen(
                SafetyReasonCode::AllergenPresent,
                "milk",
            )],
        }],
        rts: RtsLabel::Review,
        freshness: VerdictFreshness::Fresh,
        evaluated_at_epoch_s: 1_700_000_000,
        engine_version: "1.0.0".to_string(),
    };
    CookSafety::new(Some(&household), Some(&evaluation))
}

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
                member_ref: Some([1; 32]),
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
        review: ReviewEligibility {
            recipe_ref: "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60".to_string(),
            can_review: true,
        },
    }
}

/// Server review eligibility, as the recipe detail would carry it.
fn eligibility(can_review: bool) -> ReviewEligibility {
    ReviewEligibility {
        recipe_ref: "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60".to_string(),
        can_review,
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
                        eligibility=eligibility(true)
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
                eligibility=eligibility(true)
                summary=ReviewSummary { average: None, count: 0 }
                reviews=vec![]
                selected_rating=None
            />
        }
    });
    assert!(form.contains("method=\"post\""), "{form}");
    assert!(form.contains("action=\"/api/reviews\""), "{form}");
    // The form submits the server reference of the recipe, never a guessed id.
    assert!(
        form.contains("name=\"recipe_id\" value=\"8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60\""),
        "{form}"
    );
    assert!(form.contains("type=\"radio\""), "{form}");
    assert!(form.contains("aria-label=\"1 de 5 estrellas\""), "{form}");
    // The group is required and the text is bounded by the server cap.
    assert!(form.contains("required"), "{form}");
    assert!(form.contains("maxlength=\"2000\""), "{form}");

    let blocked = render(Locale::Es, || {
        view! {
            <ReviewScreen
                state=ScreenState::Content
                recipe_id=RecipeId(1)
                recipe_title="Crema catalana".to_string()
                eligibility=eligibility(false)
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
fn local_cooking_progress_never_enables_the_review_form() {
    // The gate is the server's eligibility. A local hint may be shown, but
    // with `can_review == false` the form stays hidden.
    let hinted = render(Locale::Es, || {
        view! {
            <ReviewScreen
                state=ScreenState::Content
                recipe_id=RecipeId(1)
                recipe_title="Crema catalana".to_string()
                eligibility=eligibility(false)
                local_progress_hint=true
                summary=ReviewSummary { average: None, count: 0 }
                reviews=vec![]
                selected_rating=None
            />
        }
    });
    assert!(
        hinted.contains("data-testid=\"review-local-hint\""),
        "{hinted}"
    );
    assert!(
        hinted.contains("data-testid=\"review-requires-cook\""),
        "{hinted}"
    );
    assert!(!hinted.contains("<form"), "{hinted}");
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
            eligibility: eligibility(true),
            summary: ReviewSummary {
                average: CentiStars::new(450).ok(),
                count: 2,
            },
            reviews: vec![],
            selected_rating: None,
        },
        PageData::Cook {
            session: cook_session(),
            steps: cook_steps(),
            ingredients: cook_ingredients(),
            safety: cook_safety(),
            now_epoch_s: 1_700_000_000,
            resumable: None,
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
fn cook_route_is_immersive_and_resumable() {
    let page = PageData::Cook {
        session: cook_session(),
        steps: cook_steps(),
        ingredients: cook_ingredients(),
        safety: cook_safety(),
        now_epoch_s: 1_700_000_000,
        resumable: Some(cook_session()),
    };
    let html = render_page(page, ScreenState::Content, Locale::Es, Theme::Dark);
    assert!(html.contains("data-cook=\"true\""), "{html}");
    assert!(html.contains("data-theme=\"dark\""), "{html}");
    // Immersive: no app header, no footer, no promotional banner.
    assert!(!html.contains("app-header"), "{html}");
    assert!(!html.contains("app-footer"), "{html}");
    // The resume action is the hero CTA of a reopened cook.
    assert!(html.contains("Tienes una cocción sin terminar"), "{html}");
    assert!(html.contains("Reanudar cocina"), "{html}");
}

#[test]
fn cook_covers_six_states_in_three_locales() {
    for locale in ALL_LOCALES {
        for state in ALL_STATES.map(|make| make()) {
            let html = render(locale, || {
                view! {
                    <CookModeScreen
                        state=state.clone()
                        session=cook_session()
                        steps=cook_steps()
                        ingredients=cook_ingredients()
                        safety=cook_safety()
                        now_epoch_s=1_700_000_000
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
fn cook_timer_bar_is_a_sticky_assertive_live_region_with_three_timers() {
    let html = render(Locale::Es, || {
        view! {
            <CookModeScreen
                state=ScreenState::Content
                session=cook_session()
                steps=cook_steps()
                ingredients=cook_ingredients()
                safety=cook_safety()
                now_epoch_s=1_700_000_000
            />
        }
    });
    assert!(html.contains("data-testid=\"timer-bar\""), "{html}");
    assert!(html.contains("aria-live=\"assertive\""), "{html}");
    assert_eq!(html.matches("data-timer-id=").count(), 3, "{html}");
    assert!(html.contains("05:00"), "{html}");
    assert!(html.contains("10:00"), "{html}");
    assert!(html.contains("01:30"), "{html}");
}

#[test]
fn cook_targets_are_64px_and_text_scales_between_24_and_40() {
    let html = render(Locale::Es, || {
        view! {
            <CookModeScreen
                state=ScreenState::Content
                session=cook_session()
                steps=cook_steps()
                ingredients=cook_ingredients()
                safety=cook_safety()
                now_epoch_s=1_700_000_000
            />
        }
    });
    assert!(html.contains("class=\"cook-target"), "{html}");
    assert!(
        html.contains("type=\"range\"")
            && html.contains("min=\"24\"")
            && html.contains("max=\"40\""),
        "{html}"
    );
    assert!(html.contains("--cook-text-px: 28"), "{html}");
    // Servings rescale the checklist through sazn-core.
    assert!(html.contains("4 raciones"), "{html}");
    assert!(html.contains("500 ml"), "{html}");
}

#[test]
fn cook_safety_pill_is_persistent_non_blocking_and_never_color_only() {
    let html = render(Locale::Es, || {
        view! {
            <CookModeScreen
                state=ScreenState::Content
                session=cook_session()
                steps=cook_steps()
                ingredients=cook_ingredients()
                safety=cook_safety()
                now_epoch_s=1_700_000_000
            />
        }
    });
    assert!(html.contains("data-testid=\"cook-safety-pill\""), "{html}");
    assert!(html.contains("aria-live=\"polite\""), "{html}");
    assert!(html.contains("No segura para tu hogar"), "{html}");
    assert!(html.contains("data-status=\"warning\""), "{html}");
    assert!(html.contains("<svg"), "icon accompanies the text: {html}");
    // Informational only: no dialog, no button inside the pill.
    assert!(!html.contains("role=\"dialog\""), "{html}");
    // No paywall, upsell or blocking modal anywhere in Cook Mode (RS-24).
    for forbidden in ["Ver planes", "paywall", "modal"] {
        assert!(!html.contains(forbidden), "{forbidden}: {html}");
    }
}

#[test]
fn cook_pill_downgrades_an_unverifiable_cache_to_unknown() {
    // The recipe prop says Warning, but with offline verification active and
    // nothing cached the pill must show Unknown, never the unverified status.
    let offline = OfflineSafety {
        verifier: VerdictVerifier::new([7; 32], "1.0.0"),
        store: Arc::new(MemoryVerdictStore::new()),
    };
    let html = render(Locale::Es, || {
        view! {
            <CookModeScreen
                state=ScreenState::Content
                session=cook_session()
                steps=cook_steps()
                ingredients=cook_ingredients()
                safety=cook_safety()
                now_epoch_s=1_700_000_000
                offline=offline
            />
        }
    });
    assert!(html.contains("data-testid=\"cook-safety-pill\""), "{html}");
    assert!(html.contains("No verificable para tu hogar"), "{html}");
    assert!(html.contains("data-status=\"unknown\""), "{html}");
    assert!(!html.contains("No segura para tu hogar"), "{html}");
}

#[test]
fn cook_has_no_paywall_in_any_state_including_restricted() {
    let html = render(Locale::Es, || {
        view! {
            <CookModeScreen
                state=ScreenState::Restricted { reset_hint: Some("en 2 horas".to_string()) }
                session=cook_session()
                steps=cook_steps()
                ingredients=cook_ingredients()
                safety=cook_safety()
                now_epoch_s=1_700_000_000
            />
        }
    });
    assert!(html.contains("Sofríe la cebolla"), "{html}");
    assert!(html.contains("data-testid=\"timer-bar\""), "{html}");
    assert!(!html.contains("Ver planes"), "{html}");
}

#[test]
fn cook_step_and_controls_speak_every_locale() {
    for (locale, expected) in [
        (Locale::Es, "Paso 1 de 3"),
        (Locale::Ca, "Pas 1 de 3"),
        (Locale::En, "Step 1 of 3"),
    ] {
        let html = render(locale, || {
            view! {
                <CookModeScreen
                    state=ScreenState::Content
                    session=cook_session()
                    steps=cook_steps()
                    ingredients=cook_ingredients()
                    safety=cook_safety()
                    now_epoch_s=1_700_000_000
                />
            }
        });
        assert!(html.contains(expected), "{locale:?}: {html}");
    }
}

#[test]
fn cook_wake_lock_fallback_is_explained_not_fatal() {
    // Without the browser the wake lock stays pending: no fallback note, and
    // the screen renders fully anyway.
    let html = render(Locale::Es, || {
        view! {
            <CookModeScreen
                state=ScreenState::Content
                session=cook_session()
                steps=cook_steps()
                ingredients=cook_ingredients()
                safety=cook_safety()
                now_epoch_s=1_700_000_000
            />
        }
    });
    assert!(html.contains("data-wake-lock=\"pending\""), "{html}");
    assert!(html.contains("Sofríe la cebolla"), "{html}");
}

#[test]
fn cook_voice_bar_is_hands_free_and_accessible_in_three_locales() {
    for (locale, state_label, mic_label) in [
        (Locale::Es, "Micrófono apagado", "Activar el micrófono"),
        (Locale::Ca, "Micròfon apagat", "Activar el micròfon"),
        (Locale::En, "Microphone off", "Turn the microphone on"),
    ] {
        let html = render(locale, || {
            view! {
                <CookModeScreen
                    state=ScreenState::Content
                    session=cook_session()
                    steps=cook_steps()
                    ingredients=cook_ingredients()
                    safety=cook_safety()
                    now_epoch_s=1_700_000_000
                />
            }
        });
        assert!(
            html.contains("data-testid=\"voice-bar\""),
            "{locale:?}: {html}"
        );
        assert!(
            html.contains("data-voice-state=\"idle\""),
            "{locale:?}: {html}"
        );
        assert!(html.contains(state_label), "{locale:?}: {html}");
        // The mic is a pressed-state toggle with an accessible name.
        assert!(
            html.contains("aria-pressed=\"false\""),
            "{locale:?}: {html}"
        );
        assert!(html.contains(mic_label), "{locale:?}: {html}");
        // The bar is a labelled group with a polite announcement, and it
        // never becomes a blocking dialog (RS-24).
        assert!(html.contains("role=\"group\""), "{locale:?}: {html}");
        assert!(html.contains("aria-live=\"polite\""), "{locale:?}: {html}");
        assert!(!html.contains("role=\"dialog\""), "{locale:?}: {html}");
    }
}

#[test]
fn voice_bar_offers_quick_actions_only_when_muted() {
    for state in [VoiceBarState::Idle, VoiceBarState::Muted] {
        let html = render(Locale::Es, || {
            view! {
                <VoiceCommandBar
                    session=RwSignal::new(cook_session())
                    total_steps=3
                    now=RwSignal::new(1_700_000_000)
                    persist=Callback::new(|()| {})
                    initial_state=state
                />
            }
        });
        assert!(
            html.contains(&format!("data-voice-state=\"{}\"", state.code())),
            "{html}"
        );
        if state == VoiceBarState::Muted {
            assert!(
                html.contains("data-testid=\"voice-quick-actions\""),
                "{html}"
            );
            assert!(html.contains("Siguiente paso"), "{html}");
            assert!(html.contains("Paso anterior"), "{html}");
            assert!(html.contains("Temporizador"), "{html}");
            assert!(html.contains("Acciones rápidas"), "{html}");
        } else {
            assert!(!html.contains("voice-quick-actions"), "{html}");
        }
    }
}

#[test]
fn cook_speak_control_is_offline_first_and_accessible_in_three_locales() {
    for (locale, read_label) in [
        (Locale::Es, "Leer el paso"),
        (Locale::Ca, "Llegeix el pas"),
        (Locale::En, "Read step aloud"),
    ] {
        let html = render(locale, || {
            view! {
                <CookModeScreen
                    state=ScreenState::Content
                    session=cook_session()
                    steps=cook_steps()
                    ingredients=cook_ingredients()
                    safety=cook_safety()
                    now_epoch_s=1_700_000_000
                />
            }
        });
        assert!(
            html.contains("data-testid=\"cook-speak\""),
            "{locale:?}: {html}"
        );
        assert!(
            html.contains("data-speak-state=\"idle\""),
            "{locale:?}: {html}"
        );
        assert!(html.contains(read_label), "{locale:?}: {html}");
        // The status region exists before its text changes, and it is polite:
        // the assertive timer bar stays the only assertive region, so reading
        // a step can never interrupt a timer announcement (RS-26).
        assert!(html.contains("role=\"status\""), "{locale:?}: {html}");
        assert_eq!(
            html.matches("aria-live=\"assertive\"").count(),
            1,
            "{locale:?}: {html}"
        );
        // No auto-speak and no paywall: the control is a plain local toggle.
        assert!(!html.contains("Ver planes"), "{locale:?}: {html}");
    }
}

#[test]
fn speak_control_renders_each_state_with_its_status() {
    for (state, expected) in [
        (SpeakState::Idle, ""),
        (SpeakState::Speaking, "Leyendo el paso en voz alta."),
        (
            SpeakState::Unsupported,
            "Este navegador no puede leer en voz alta. El paso sigue en pantalla.",
        ),
    ] {
        let html = render(Locale::Es, || {
            view! {
                <SpeakStepButton
                    text=Memo::new(|_| "Sofríe la cebolla".to_owned())
                    initial_state=state
                />
            }
        });
        assert!(
            html.contains(&format!("data-speak-state=\"{}\"", state.code())),
            "{html}"
        );
        assert!(html.contains("aria-live=\"polite\""), "{html}");
        assert!(html.contains("aria-atomic=\"true\""), "{html}");
        if expected.is_empty() {
            assert!(!html.contains("Leyendo"), "{html}");
        } else {
            assert!(html.contains(expected), "{html}");
        }
    }
}

#[test]
fn detail_servings_stepper_stops_acting_at_its_limits() {
    let at_max = render(Locale::Es, || {
        view! {
            <RecipeDetailScreen
                state=ScreenState::Content
                detail=Some(sample_detail(
                    SafetyStatus::Safe,
                    RtsLabel::Verified,
                    VerdictFreshness::Fresh,
                ))
                servings=24
            />
        }
    });
    assert!(at_max.contains("aria-disabled=\"true\""), "{at_max}");
    assert!(at_max.contains("?servings=23"), "{at_max}");
    assert!(!at_max.contains("?servings=25"), "{at_max}");

    let in_range = render(Locale::Es, || {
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
    // Only the truly disabled control says so; an enabled link never claims
    // aria-disabled="false".
    assert!(!in_range.contains("aria-disabled"), "{in_range}");
    assert!(in_range.contains("?servings=3"), "{in_range}");
    assert!(in_range.contains("?servings=5"), "{in_range}");
}

#[test]
fn ratings_are_named_by_hidden_text_not_a_generic_aria_label() {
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
    // `aria-label` on a <p> is ignored by assistive tech; the name now lives
    // in a visually hidden span, with the decorative text hidden from AT.
    assert!(html.contains("class=\"visually-hidden\""), "{html}");
    assert!(html.contains("Valoración media: 4,5 sobre 5"), "{html}");
    assert!(!html.contains("data-small\" aria-label"), "{html}");
}

#[test]
fn cook_has_a_level_one_heading_for_the_recipe() {
    let html = render(Locale::Es, || {
        view! {
            <CookModeScreen
                state=ScreenState::Content
                session=cook_session()
                steps=cook_steps()
                ingredients=cook_ingredients()
                safety=cook_safety()
                now_epoch_s=1_700_000_000
            />
        }
    });
    assert!(html.contains("<h1"), "cook needs an h1: {html}");
    assert!(html.contains("Crema catalana"), "{html}");
    assert!(html.contains("visually-hidden"), "{html}");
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
