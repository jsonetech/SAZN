//! Server-side rendering entry points.

use leptos::prelude::*;

use crate::app::{App, PageData};
use crate::i18n::Locale;
use crate::shell::AppShell;
use crate::state::ScreenState;
use crate::theme::Theme;

/// Renders one complete HTML document for a page.
///
/// Creates a Leptos owner so context (`Locale`, `Theme`) and reactive values
/// work outside a running server: tests and tooling can call it directly.
#[must_use]
pub fn render_page(page: PageData, state: ScreenState, locale: Locale, theme: Theme) -> String {
    let title = page.title(locale);
    let active = page.nav();
    let immersive = matches!(page, PageData::Cook { .. });
    let owner = Owner::new();
    owner.with(|| {
        view! {
            <AppShell
                locale=locale
                theme=theme
                title=title
                active=active
                immersive=immersive
            >
                <App page=page state=state/>
            </AppShell>
        }
        .to_html()
    })
}
