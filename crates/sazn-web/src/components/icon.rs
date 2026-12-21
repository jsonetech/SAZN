//! Inline icons bundled with the app.
//!
//! SVG only: never emoji in safety UI (they vary between platforms). Icons
//! are decorative by default and carry a label only when they are the sole
//! carrier of meaning.

use leptos::prelude::*;

/// One bundled glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconName {
    /// Check inside a circle: safe.
    CheckCircle,
    /// Triangle with an exclamation mark: warning.
    AlertTriangle,
    /// Circle with a question mark: unknown.
    HelpCircle,
    /// Magnifier: search.
    Search,
    /// Clock: time or timer.
    Clock,
    /// Star: rating.
    Star,
    /// Left chevron: back.
    ChevronLeft,
    /// Right chevron: forward.
    ChevronRight,
    /// Crossed-out signal: offline.
    WifiOff,
    /// Padlock: plan restriction.
    Lock,
    /// Circular arrow: retry.
    Refresh,
    /// Flame: cooking.
    Flame,
    /// Microphone: voice commands on.
    Mic,
    /// Crossed-out microphone: voice paused.
    MicOff,
    /// Speaker: read the step aloud.
    Volume,
    /// Shield with a check: a sealed, verified verdict.
    ShieldCheck,
}

impl IconName {
    /// Stable ASCII code used in tests.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::CheckCircle => "check-circle",
            Self::AlertTriangle => "alert-triangle",
            Self::HelpCircle => "help-circle",
            Self::Search => "search",
            Self::Clock => "clock",
            Self::Star => "star",
            Self::ChevronLeft => "chevron-left",
            Self::ChevronRight => "chevron-right",
            Self::WifiOff => "wifi-off",
            Self::Lock => "lock",
            Self::Refresh => "refresh",
            Self::Flame => "flame",
            Self::Mic => "mic",
            Self::MicOff => "mic-off",
            Self::Volume => "volume",
            Self::ShieldCheck => "shield-check",
        }
    }
}

/// Inline SVG icon.
#[component]
pub fn Icon(
    /// Which glyph to draw.
    name: IconName,
    /// Accessible label. When absent the icon is decorative.
    #[prop(optional, into)]
    label: Option<String>,
) -> impl IntoView {
    let decorative = label.is_none();
    let hidden = if decorative { "true" } else { "false" };
    let class = format!("icon icon--{}", name.code());
    view! {
        <svg
            class=class
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            focusable="false"
            aria-hidden=hidden
            aria-label=label
        >
            {glyph(name)}
        </svg>
    }
}

/// The path elements of one glyph.
fn glyph(name: IconName) -> impl IntoView {
    match name {
        IconName::CheckCircle => view! {
            <circle cx="12" cy="12" r="10"/>
            <path d="m9 12 2 2 4-4"/>
        }
        .into_any(),
        IconName::AlertTriangle => view! {
            <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/>
            <path d="M12 9v4"/>
            <path d="M12 17h.01"/>
        }
        .into_any(),
        IconName::HelpCircle => view! {
            <circle cx="12" cy="12" r="10"/>
            <path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/>
            <path d="M12 17h.01"/>
        }
        .into_any(),
        IconName::Search => view! {
            <circle cx="11" cy="11" r="8"/>
            <path d="m21 21-4.3-4.3"/>
        }
        .into_any(),
        IconName::Clock => view! {
            <circle cx="12" cy="12" r="10"/>
            <polyline points="12 6 12 12 16 14"/>
        }
        .into_any(),
        IconName::Star => view! {
            <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26"/>
        }
        .into_any(),
        IconName::ChevronLeft => view! {
            <path d="m15 18-6-6 6-6"/>
        }
        .into_any(),
        IconName::ChevronRight => view! {
            <path d="m9 18 6-6-6-6"/>
        }
        .into_any(),
        IconName::WifiOff => view! {
            <line x1="2" y1="2" x2="22" y2="22"/>
            <path d="M8.5 16.5a5 5 0 0 1 7 0"/>
            <path d="M2 8.82a15 15 0 0 1 4.17-2.65"/>
            <path d="M10.66 5c4.01-.36 8.14.9 11.34 3.76"/>
            <path d="M16.85 11.25a10 10 0 0 1 2.22 1.68"/>
            <path d="M5 13a10 10 0 0 1 5.24-2.76"/>
            <line x1="12" y1="20" x2="12.01" y2="20"/>
        }
        .into_any(),
        IconName::Lock => view! {
            <rect x="3" y="11" width="18" height="11" rx="2"/>
            <path d="M7 11V7a5 5 0 0 1 10 0v4"/>
        }
        .into_any(),
        IconName::Refresh => view! {
            <path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/>
            <path d="M21 3v5h-5"/>
            <path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/>
            <path d="M8 16H3v5"/>
        }
        .into_any(),
        IconName::Flame => view! {
            <path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5"/>
        }
        .into_any(),
        IconName::Mic => view! {
            <path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3"/>
            <path d="M19 10v2a7 7 0 0 1-14 0v-2"/>
            <line x1="12" y1="19" x2="12" y2="22"/>
        }
        .into_any(),
        IconName::MicOff => view! {
            <line x1="2" y1="2" x2="22" y2="22"/>
            <path d="M9 9v3a3 3 0 0 0 5.12 2.12"/>
            <path d="M15 9.34V5a3 3 0 0 0-5.94-.6"/>
            <path d="M19 10v2a7 7 0 0 1-.11 1.23"/>
            <path d="M5 10v2a7 7 0 0 0 12 5"/>
            <line x1="12" y1="19" x2="12" y2="22"/>
        }
        .into_any(),
        IconName::Volume => view! {
            <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/>
            <path d="M15.54 8.46a5 5 0 0 1 0 7.07"/>
            <path d="M19.07 4.93a10 10 0 0 1 0 14.14"/>
        }
        .into_any(),
        IconName::ShieldCheck => view! {
            <path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/>
            <path d="m9 12 2 2 4-4"/>
        }
        .into_any(),
    }
}

#[cfg(all(feature = "ssr", test))]
mod tests {
    use leptos::prelude::*;

    use super::{Icon, IconName};

    #[test]
    fn decorative_icons_are_hidden_from_assistive_tech() {
        let html = Owner::new().with(|| view! { <Icon name=IconName::CheckCircle/> }.to_html());
        assert!(html.contains("aria-hidden=\"true\""), "{html}");
        assert!(html.contains("viewBox=\"0 0 24 24\""), "{html}");
        assert!(!html.contains("aria-label"), "{html}");
    }

    #[test]
    fn labelled_icons_are_exposed() {
        let html =
            Owner::new().with(|| view! { <Icon name=IconName::Flame label="Cocinar"/> }.to_html());
        assert!(html.contains("aria-hidden=\"false\""), "{html}");
        assert!(html.contains("aria-label=\"Cocinar\""), "{html}");
    }
}
