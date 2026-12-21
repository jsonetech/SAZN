//! Safety surfaces: badges, trust label, seal and confidence.
//!
//! The client never evaluates safety (RS-23): these components reflect a
//! verdict computed by the server. Color is reinforcement, never the signal:
//! every badge has an icon, text and an accessible name.

use leptos::prelude::*;
use sazn_core::num::ConfidenceBp;
use sazn_proto::{
    MemberVerdict, RtsLabel, SafetyReason, SafetyReasonCode, SafetyStatus, VerdictFreshness,
};

use crate::components::icon::{Icon, IconName};
use crate::i18n::{t_args, template, use_locale, Locale};

/// Localized name of an allergen code, falling back to the code itself.
fn allergen_name(locale: Locale, code: &str) -> String {
    let key = format!("allergen.{code}");
    let name = template(locale, &key);
    if name == key.as_str() {
        code.to_string()
    } else {
        name.to_string()
    }
}

/// Localized text of one reason.
fn reason_text(locale: Locale, reason: &SafetyReason) -> String {
    let key = match reason.code {
        SafetyReasonCode::AllergenPresent => "safety.reason.allergen_present",
        SafetyReasonCode::MayContainTraces => "safety.reason.may_contain_traces",
        SafetyReasonCode::UnresolvedIngredient => "safety.reason.unresolved_ingredient",
        SafetyReasonCode::LowConfidence => "safety.reason.low_confidence",
        SafetyReasonCode::NoIngredients => "safety.reason.no_ingredients",
    };
    match reason.code {
        SafetyReasonCode::AllergenPresent | SafetyReasonCode::MayContainTraces => {
            let code = reason.allergen.as_deref().unwrap_or("");
            let allergen = allergen_name(locale, code);
            t_args(locale, key, &[("allergen", &allergen)])
        }
        _ => template(locale, key).to_string(),
    }
}

/// Localized labels of every reason behind a verdict.
pub(crate) fn reason_texts(locale: Locale, reasons: &[SafetyReason]) -> Vec<String> {
    reasons
        .iter()
        .map(|reason| reason_text(locale, reason))
        .collect()
}

/// Per-member safety badge. Never color-only: icon + text + `aria-label`.
#[component]
pub fn SafetyBadge(
    /// Alias of the member (for example "Ana").
    member_alias: String,
    /// Verdict already computed by the server.
    verdict: MemberVerdict,
    /// Freshness of the cached verdict; stale ones display as unknown.
    #[prop(default = VerdictFreshness::Fresh)]
    freshness: VerdictFreshness,
) -> impl IntoView {
    let locale = use_locale();
    let status = verdict.display_status(freshness);
    let (icon, color, text_key, aria_key) = match status {
        SafetyStatus::Safe => (
            IconName::CheckCircle,
            "var(--success)",
            "safety.safe_for",
            "safety.aria_safe",
        ),
        SafetyStatus::Warning => (
            IconName::AlertTriangle,
            "var(--warning)",
            "safety.warning_for",
            "safety.aria_warning",
        ),
        SafetyStatus::Unknown => (
            IconName::HelpCircle,
            "var(--text-muted)",
            "safety.unknown_for",
            "safety.aria_unknown",
        ),
    };
    let reasons = reason_texts(locale, &verdict.reasons);
    let reasons_joined = reasons.join(", ");
    let text = t_args(locale, text_key, &[("alias", &member_alias)]);
    let aria = t_args(
        locale,
        aria_key,
        &[("alias", &member_alias), ("reasons", &reasons_joined)],
    );
    let style = format!("--badge-color: {color}");
    let show_reasons = status != SafetyStatus::Safe && !reasons.is_empty();
    let reasons_view = show_reasons.then(|| {
        let reasons_joined = reasons_joined.clone();
        view! { <span class="safety-badge__reasons">{reasons_joined}</span> }
    });
    view! {
        <span
            class="safety-badge"
            role="img"
            aria-label=aria
            style=style
            data-status=status.code()
        >
            <Icon name=icon/>
            <span class="safety-badge__text">{text}</span>
            {reasons_view}
        </span>
    }
}

/// Qualitative trust label of the recipe data. Never shown as a number.
#[component]
pub fn RtsBadge(
    /// Trust label computed by the server.
    rts: RtsLabel,
) -> impl IntoView {
    let locale = use_locale();
    let (icon, key) = match rts {
        RtsLabel::Verified => (IconName::CheckCircle, "rts.verified"),
        RtsLabel::Review => (IconName::AlertTriangle, "rts.review"),
        RtsLabel::Incomplete => (IconName::HelpCircle, "rts.incomplete"),
    };
    let label = template(locale, key);
    let aria = t_args(locale, "rts.aria", &[("rts", label)]);
    view! {
        <span class="rts-badge" role="img" aria-label=aria data-rts=rts.code()>
            <Icon name=icon/>
            <span class="rts-badge__text">{label}</span>
        </span>
    }
}

/// "Verified by SAZN" seal.
///
/// Render it only when `RtsLabel::Verified` and every member is safe; the
/// detail screen enforces that with [`sazn_proto::SafetyEvaluation::allows_seal`].
#[component]
pub fn SafetySeal() -> impl IntoView {
    view! {
        <p class="safety-seal" role="note" data-testid="safety-seal">
            <Icon name=IconName::CheckCircle/>
            <span class="safety-seal__text">{crate::i18n::tr("detail.seal")}</span>
            <span class="safety-seal__note data-small">{crate::i18n::tr("detail.seal_note")}</span>
        </p>
    }
}

/// Confidence of the evaluated data, as a labeled meter with a number.
#[component]
pub fn ConfidenceField(
    /// Confidence in basis points.
    confidence: ConfidenceBp,
) -> impl IntoView {
    let locale = use_locale();
    let percent = confidence.value().div_euclid(100);
    let label = template(locale, "confidence.label");
    let style = format!("--confidence: {percent}%");
    view! {
        <div
            class="confidence"
            role="progressbar"
            aria-label=label
            aria-valuemin="0"
            aria-valuemax="100"
            aria-valuenow=percent
            style=style
        >
            <span class="confidence__label data-small">{label}</span>
            <span class="confidence__value data-small">{format!("{percent}%")}</span>
        </div>
    }
}

#[cfg(all(feature = "ssr", test))]
mod tests {
    use leptos::prelude::*;
    use sazn_core::num::ConfidenceBp;
    use sazn_proto::{
        MemberVerdict, SafetyReason, SafetyReasonCode, SafetyStatus, VerdictFreshness,
    };

    use super::{ConfidenceField, RtsBadge, SafetyBadge};
    use crate::i18n::Locale;
    use sazn_proto::RtsLabel;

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

    fn verdict(status: SafetyStatus, reasons: Vec<SafetyReason>) -> MemberVerdict {
        MemberVerdict {
            member_alias: "Ana".into(),
            member_ref: Some([1; 32]),
            status,
            confidence_bp: ConfidenceBp::CERTAIN,
            reasons,
        }
    }

    #[test]
    fn safe_badge_shows_icon_text_and_aria_in_three_languages() {
        let es = render(
            Locale::Es,
            || view! { <SafetyBadge member_alias="Ana".to_string() verdict=verdict(SafetyStatus::Safe, vec![])/> },
        );
        assert!(es.contains("Apta para Ana"), "{es}");
        assert!(
            es.contains("aria-label=\"Ana puede comer esta receta sin riesgo conocido.\""),
            "{es}"
        );
        assert!(
            es.contains("aria-hidden=\"true\""),
            "icon must be decorative next to the text: {es}"
        );
        let ca = render(
            Locale::Ca,
            || view! { <SafetyBadge member_alias="Ana".to_string() verdict=verdict(SafetyStatus::Safe, vec![])/> },
        );
        assert!(ca.contains("Apta per a Ana"), "{ca}");
        let en = render(
            Locale::En,
            || view! { <SafetyBadge member_alias="Ana".to_string() verdict=verdict(SafetyStatus::Safe, vec![])/> },
        );
        assert!(en.contains("Safe for Ana"), "{en}");
    }

    #[test]
    fn warning_badge_names_the_allergen_and_never_says_maybe() {
        let html = render(Locale::Es, || {
            view! {
                <SafetyBadge
                    member_alias="Ana".to_string()
                    verdict=verdict(
                        SafetyStatus::Warning,
                        vec![SafetyReason::with_allergen(SafetyReasonCode::AllergenPresent, "milk")],
                    )
                />
            }
        });
        assert!(html.contains("No apta para Ana"), "{html}");
        assert!(html.contains("contiene leche"), "{html}");
        assert!(!html.to_lowercase().contains("puede que"), "{html}");
        assert!(html.contains("No la sirvas tal cual"), "{html}");
    }

    #[test]
    fn stale_verdict_renders_as_unknown() {
        let html = render(Locale::Es, || {
            view! {
                <SafetyBadge
                    member_alias="Ana".to_string()
                    verdict=verdict(SafetyStatus::Safe, vec![])
                    freshness=VerdictFreshness::Stale
                />
            }
        });
        assert!(html.contains("Sin verificar para Ana"), "{html}");
        assert!(!html.contains("Apta para Ana"), "{html}");
    }

    #[test]
    fn rts_badge_is_text_not_number() {
        let html = render(Locale::En, || view! { <RtsBadge rts=RtsLabel::Verified/> });
        assert!(html.contains("Verified data"), "{html}");
        assert!(html.contains("data-rts=\"verified\""), "{html}");
    }

    #[test]
    fn confidence_is_a_labeled_meter() {
        let html = render(
            Locale::Es,
            || view! { <ConfidenceField confidence=ConfidenceBp::CERTAIN/> },
        );
        assert!(html.contains("role=\"progressbar\""), "{html}");
        assert!(html.contains("aria-valuenow=\"100\""), "{html}");
        assert!(html.contains("100%"), "{html}");
    }
}
