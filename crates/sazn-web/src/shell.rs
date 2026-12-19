//! App shell: the full HTML document, header, navigation and footer.

use leptos::prelude::*;

use crate::i18n::{tr, use_locale, Locale};
use crate::theme::{use_theme, Theme};

/// Top-level navigation entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NavItem {
    /// Recipe library.
    Library,
}

/// Full HTML document for one page.
///
/// Provides [`Locale`] and [`Theme`] in context for every descendant, then
/// renders the header, the page content and the footer.
#[component]
pub fn AppShell(
    /// Active locale.
    locale: Locale,
    /// Active theme.
    theme: Theme,
    /// Document title.
    title: String,
    /// Navigation entry to mark as current.
    active: Option<NavItem>,
    /// Cook Mode: hides the app chrome and forces the cook palette (RS-22).
    #[prop(default = false)]
    immersive: bool,
    /// Page content.
    children: Children,
) -> impl IntoView {
    provide_context(locale);
    provide_context(theme);
    let cook = immersive.then_some("true");
    let main_class = immersive.then_some("main--cook");
    view! {
        <!DOCTYPE html>
        <html lang=locale.code() data-theme=theme.attr() data-cook=cook>
            <head>
                <meta charset="utf-8"/>
                <meta name="viewport" content="width=device-width, initial-scale=1"/>
                <title>{title}</title>
                <link rel="stylesheet" href="/style/tokens.css"/>
                <link rel="stylesheet" href="/style/app.css"/>
            </head>
            <body>
                <a class="skip-link" href="#main">
                    {tr("shell.skip")}
                </a>
                {(!immersive).then(|| view! { <AppHeader active=active/> })}
                <main id="main" tabindex="-1" class=main_class>
                    {children()}
                </main>
                {(!immersive).then(|| view! { <AppFooter/> })}
            </body>
        </html>
    }
}

/// Brand mark: a bowl with steam, drawn with the current color.
#[component]
pub fn BrandCrest() -> impl IntoView {
    view! {
        <svg
            class="brand-crest"
            viewBox="0 0 32 32"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            focusable="false"
            aria-hidden="true"
        >
            <circle cx="16" cy="16" r="15"/>
            <path d="M9 14h14c0 5-3 8-7 8s-7-3-7-8z" fill="currentColor" stroke="none"/>
            <path d="M13 10c0-2 2-2 2-4"/>
            <path d="M17 10c0-2 2-2 2-4"/>
        </svg>
    }
}

/// Header with the brand, main navigation and display switchers.
#[component]
pub fn AppHeader(
    /// Navigation entry to mark as current.
    active: Option<NavItem>,
) -> impl IntoView {
    let locale = use_locale();
    let theme = use_theme();
    let current = (active == Some(NavItem::Library)).then_some("page");
    view! {
        <header class="app-header glass">
            <a class="brand" href="/">
                <BrandCrest/>
                <span class="brand__name">"SAZN"</span>
            </a>
            <nav class="app-nav" aria-label=tr("shell.nav_label")>
                <ul class="app-nav__list">
                    <li>
                        <a class="app-nav__link" href="/" aria-current=current>
                            {tr("shell.nav_library")}
                        </a>
                    </li>
                </ul>
            </nav>
            <div class="app-controls">
                <LocaleSwitcher locale=locale/>
                <ThemeSwitcher theme=theme/>
            </div>
        </header>
    }
}

/// Footer with the product line.
#[component]
pub fn AppFooter() -> impl IntoView {
    view! {
        <footer class="app-footer">
            <p class="data-small">{tr("shell.footer")}</p>
        </footer>
    }
}

/// Language switcher. Links only: it works without JavaScript.
#[component]
pub fn LocaleSwitcher(
    /// Active locale.
    locale: Locale,
) -> impl IntoView {
    view! {
        <nav class="switcher" aria-label=tr("shell.locale_label")>
            <ul class="switcher__list">
                {Locale::ALL
                    .into_iter()
                    .map(|candidate| {
                        let current = (candidate == locale).then_some("true");
                        view! {
                            <li>
                                <a
                                    class="switcher__link"
                                    href=format!("?lang={}", candidate.code())
                                    hreflang=candidate.code()
                                    lang=candidate.code()
                                    aria-current=current
                                >
                                    {candidate.endonym()}
                                </a>
                            </li>
                        }
                    })
                    .collect_view()}
            </ul>
        </nav>
    }
}

/// Theme switcher. Links only: it works without JavaScript.
#[component]
pub fn ThemeSwitcher(
    /// Active theme.
    theme: Theme,
) -> impl IntoView {
    view! {
        <nav class="switcher" aria-label=tr("shell.theme_label")>
            <ul class="switcher__list">
                {Theme::ALL
                    .into_iter()
                    .map(|candidate| {
                        let current = (candidate == theme).then_some("true");
                        view! {
                            <li>
                                <a
                                    class="switcher__link"
                                    href=format!("?theme={}", candidate.attr())
                                    aria-current=current
                                >
                                    {tr(candidate.label_key())}
                                </a>
                            </li>
                        }
                    })
                    .collect_view()}
            </ul>
        </nav>
    }
}

#[cfg(all(feature = "ssr", test))]
mod tests {
    use leptos::prelude::*;

    use super::{AppShell, NavItem};
    use crate::i18n::Locale;
    use crate::theme::Theme;

    fn render_document(locale: Locale, theme: Theme) -> String {
        Owner::new().with(|| {
            view! {
                <AppShell locale=locale theme=theme title="SAZN".to_string() active=Some(NavItem::Library)>
                    <p>"contenido"</p>
                </AppShell>
            }
            .to_html()
        })
    }

    #[test]
    fn document_has_lang_and_theme_attributes() {
        let html = render_document(Locale::Ca, Theme::Dark);
        assert!(html.starts_with("<!DOCTYPE html>"), "{html}");
        assert!(html.contains("lang=\"ca\""), "{html}");
        assert!(html.contains("data-theme=\"dark\""), "{html}");
        assert!(html.contains("href=\"/style/tokens.css\""), "{html}");
    }

    #[test]
    fn shell_has_skip_link_and_landmarks() {
        let html = render_document(Locale::Es, Theme::Light);
        assert!(html.contains("class=\"skip-link\""), "{html}");
        assert!(html.contains("href=\"#main\""), "{html}");
        assert!(html.contains("<main id=\"main\""), "{html}");
        assert!(
            html.contains("aria-label=\"Navegación principal\""),
            "{html}"
        );
        assert!(html.contains("aria-current=\"page\""), "{html}");
        assert!(html.contains("Saltar al contenido"), "{html}");
    }

    #[test]
    fn switchers_mark_the_active_choices() {
        let html = render_document(Locale::En, Theme::HighContrast);
        assert!(html.contains("hreflang=\"en\""), "{html}");
        assert!(html.contains("href=\"?theme=hc\""), "{html}");
        assert!(html.contains("data-theme=\"hc\""), "{html}");
        assert!(html.contains("High contrast"), "{html}");
    }
}
