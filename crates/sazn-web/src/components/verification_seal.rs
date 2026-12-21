//! The visible verification seal: display facts of a sealed verdict.
//!
//! The seal is the surface over machinery that already exists (`sazn-receipt`
//! bundle verification, the `sazn-verify` CLI and `scripts/verify-bundle.sh`).
//! It states authorship, date and log position - never that the verdict is
//! correct. Never color-only (RS-D23): every state has text, and the icon is
//! decorative.

use leptos::prelude::*;
use sazn_proto::SealView;

use crate::components::icon::{Icon, IconName};
use crate::i18n::{template, use_locale};

/// Verification seal of a verdict whose bundle verified.
///
/// Renders a clay panel with the receipt id (short form plus a copy button),
/// the evaluation date, the engine version, the log position, the anchoring
/// state, the fixed limit text and a download link to the bundle.
#[component]
pub fn VerificationSeal(
    /// Display facts of the sealed verdict.
    seal: SealView,
) -> impl IntoView {
    let locale = use_locale();
    let short_id = seal.receipt_short_id();
    let receipt_id = seal.receipt_id_hex.clone();
    let evaluated_at = seal.evaluated_at_display.clone();
    let engine_version = seal.engine_version.clone();
    let position = format!("{} / {}", seal.leaf_index, seal.tree_size);
    let anchored = seal.anchored;
    let anchor_key = if anchored {
        "seal.anchored"
    } else {
        "seal.in_log"
    };
    let anchored_code = if anchored { "true" } else { "false" };
    let bundle_url = seal.bundle_url.clone();
    let copy = move |_| copy_to_clipboard(&receipt_id);
    view! {
        <section class="clay-panel verification-seal" aria-label=template(locale, "seal.aria")>
            <div class="verification-seal__head">
                <Icon name=IconName::ShieldCheck/>
                <h2 class="verification-seal__title">{template(locale, "seal.title")}</h2>
            </div>
            <dl class="verification-seal__facts">
                <div class="verification-seal__fact">
                    <dt>{template(locale, "seal.receipt")}</dt>
                    <dd>
                        <code class="verification-seal__id data-small">{short_id}</code>
                        <button
                            type="button"
                            class="button verification-seal__copy"
                            aria-label=template(locale, "seal.copy_aria")
                            on:click=copy
                        >
                            {template(locale, "seal.copy")}
                        </button>
                    </dd>
                </div>
                <div class="verification-seal__fact">
                    <dt>{template(locale, "seal.evaluated")}</dt>
                    <dd class="data-small">{evaluated_at}</dd>
                </div>
                <div class="verification-seal__fact">
                    <dt>{template(locale, "seal.engine")}</dt>
                    <dd class="data-small">{engine_version}</dd>
                </div>
                <div class="verification-seal__fact">
                    <dt>{template(locale, "seal.position")}</dt>
                    <dd class="data-small" data-testid="seal-position">{position}</dd>
                </div>
                <div class="verification-seal__fact">
                    <dt>{template(locale, "seal.anchor")}</dt>
                    <dd class="verification-seal__anchor data-small" data-anchored=anchored_code>
                        {template(locale, anchor_key)}
                    </dd>
                </div>
            </dl>
            <p class="verification-seal__limit data-small">{template(locale, "seal.limit")}</p>
            <a class="verification-seal__download" href=bundle_url download="">
                {template(locale, "seal.download")}
            </a>
        </section>
    }
}

/// Copies `text` to the system clipboard; a no-op outside the browser.
fn copy_to_clipboard(text: &str) {
    #[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
    imp::copy_to_clipboard(text);
    #[cfg(not(all(target_arch = "wasm32", feature = "hydrate")))]
    let _ = text;
}

/// Browser implementation: `navigator.clipboard.writeText(text)`, best effort.
///
/// Goes through `js_sys::Reflect` so no `web-sys` Clipboard binding is needed.
#[cfg(all(target_arch = "wasm32", feature = "hydrate"))]
mod imp {
    use wasm_bindgen::{JsCast, JsValue};

    pub fn copy_to_clipboard(text: &str) {
        let global = js_sys::global();
        let Ok(navigator) = js_sys::Reflect::get(&global, &JsValue::from_str("navigator")) else {
            return;
        };
        let Ok(clipboard) = js_sys::Reflect::get(&navigator, &JsValue::from_str("clipboard"))
        else {
            return;
        };
        let Ok(write_text) = js_sys::Reflect::get(&clipboard, &JsValue::from_str("writeText"))
        else {
            return;
        };
        let Ok(write_text) = write_text.dyn_into::<js_sys::Function>() else {
            return;
        };
        let _ = write_text.call1(&clipboard, &JsValue::from_str(text));
    }
}

#[cfg(all(feature = "ssr", test))]
mod tests {
    use leptos::prelude::*;
    use sazn_proto::SealView;

    use super::VerificationSeal;
    use crate::i18n::Locale;

    fn render(locale: Locale, seal: SealView) -> String {
        Owner::new().with(|| {
            provide_context(locale);
            view! { <VerificationSeal seal=seal/> }.into_any().to_html()
        })
    }

    fn seal(anchored: bool) -> SealView {
        SealView {
            receipt_id_hex: "0123456789abcdef".to_owned(),
            evaluated_at_display: "20/12/2026 10:30".to_owned(),
            engine_version: "1.2.3".to_owned(),
            leaf_index: 3,
            tree_size: 8,
            anchored,
            bundle_url: "/bundles/verdict.json".to_owned(),
        }
    }

    #[test]
    fn seal_renders_the_facts_in_three_locales() {
        let cases = [
            (
                Locale::Es,
                "aria-label=\"Sello de verificación del veredicto\"",
                "Recibo",
                "Esto prueba que SAZN emitió este veredicto en esta fecha. No prueba que el veredicto sea correcto.",
            ),
            (
                Locale::Ca,
                "aria-label=\"Segell de verificació del veredicte\"",
                "Rebut",
                "Això prova que SAZN va emetre aquest veredicte en aquesta data. No prova que el veredicte sigui correcte.",
            ),
            (
                Locale::En,
                "aria-label=\"Verdict verification seal\"",
                "Receipt",
                "This proves SAZN issued this verdict on this date. It does not prove the verdict is correct.",
            ),
        ];
        for (locale, aria, receipt_label, limit) in cases {
            let html = render(locale, seal(true));
            assert!(html.contains(aria), "{locale:?}: {html}");
            assert!(html.contains(receipt_label), "{locale:?}: {html}");
            assert!(html.contains(limit), "{locale:?}: {html}");
            assert!(html.contains("0123456789ab"), "{locale:?}: {html}");
            assert!(html.contains("20/12/2026 10:30"), "{locale:?}: {html}");
            assert!(html.contains("1.2.3"), "{locale:?}: {html}");
            assert!(html.contains("3 / 8"), "{locale:?}: {html}");
            assert!(
                html.contains("href=\"/bundles/verdict.json\""),
                "{locale:?}: {html}"
            );
            assert!(html.contains("download=\"\""), "{locale:?}: {html}");
            assert!(
                html.contains("aria-hidden=\"true\""),
                "the shield icon must be decorative: {html}"
            );
        }
    }

    #[test]
    fn anchor_variants_differ_in_text_not_only_color() {
        let anchored = render(Locale::Es, seal(true));
        assert!(anchored.contains("Sellado por TSA"), "{anchored}");
        assert!(!anchored.contains("Solo en el registro"), "{anchored}");
        assert!(anchored.contains("data-anchored=\"true\""), "{anchored}");
        let in_log = render(Locale::Es, seal(false));
        assert!(in_log.contains("Solo en el registro"), "{in_log}");
        assert!(!in_log.contains("Sellado por TSA"), "{in_log}");
        assert!(in_log.contains("data-anchored=\"false\""), "{in_log}");
    }

    #[test]
    fn the_full_receipt_id_never_renders_and_short_ids_stay_whole() {
        let html = render(Locale::Es, seal(true));
        assert!(!html.contains("0123456789abcdef"), "{html}");
        let mut short = seal(true);
        short.receipt_id_hex = "abc".to_owned();
        let html = render(Locale::Es, short);
        assert!(html.contains(">abc</code>"), "{html}");
    }
}
