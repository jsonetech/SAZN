//! Shared presentations of the six UI states (BLUEPRINT §9).
//!
//! Each state component receives already-localized text; screens own their
//! i18n keys and decide which state applies.

use leptos::prelude::*;

use crate::components::icon::{Icon, IconName};
use crate::i18n::tr;

/// Shape of a loading placeholder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SkeletonKind {
    /// A recipe card placeholder.
    #[default]
    Card,
    /// A heading placeholder.
    Title,
    /// A paragraph placeholder.
    Text,
}

impl SkeletonKind {
    /// Stable ASCII code used as a CSS modifier and in tests.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Card => "card",
            Self::Title => "title",
            Self::Text => "text",
        }
    }
}

/// Loading placeholder. Always a skeleton, never a spinner over content.
#[component]
pub fn Skeleton(
    /// Shape to draw.
    #[prop(default = SkeletonKind::Card)]
    kind: SkeletonKind,
) -> impl IntoView {
    view! {
        <div class=format!("skeleton skeleton--{}", kind.code()) aria-hidden="true"></div>
    }
}

/// Empty state with a useful next action.
#[component]
pub fn EmptyState(
    /// Short title, already localized.
    title: String,
    /// One or two sentences explaining what to do.
    body: String,
    /// Optional call to action.
    #[prop(optional, into)]
    action_href: Option<String>,
    /// Label of the call to action.
    #[prop(optional, into)]
    action_label: Option<String>,
) -> impl IntoView {
    let action = action_href.zip(action_label).map(|(href, label)| {
        view! { <a class="button button--primary" href=href>{label}</a> }
    });
    view! {
        <div class="state state--empty" role="status" data-testid="state-empty">
            <Icon name=IconName::HelpCircle/>
            <h2 class="state__title">{title}</h2>
            <p class="state__body">{body}</p>
            {action}
        </div>
    }
}

/// Error state: what happened, what to do, and a retry.
#[component]
pub fn ErrorState(
    /// Short title, already localized.
    title: String,
    /// What the user can do about it.
    body: String,
    /// Where retrying leads.
    #[prop(optional, into)]
    retry_href: Option<String>,
) -> impl IntoView {
    let retry = retry_href.map(|href| {
        view! {
            <a class="button" href=href>
                <Icon name=IconName::Refresh/>
                {tr("action.retry")}
            </a>
        }
    });
    view! {
        <div class="state state--error" role="alert" data-testid="state-error">
            <Icon name=IconName::AlertTriangle/>
            <h2 class="state__title">{title}</h2>
            <p class="state__body">{body}</p>
            {retry}
        </div>
    }
}

/// Offline state: says what keeps working.
#[component]
pub fn OfflineState(
    /// Short title, already localized.
    title: String,
    /// What still works without a connection.
    body: String,
) -> impl IntoView {
    view! {
        <div class="state state--offline" role="status" data-testid="state-offline">
            <Icon name=IconName::WifiOff/>
            <h2 class="state__title">{title}</h2>
            <p class="state__body">{body}</p>
        </div>
    }
}

/// Plan or quota restriction: never blocks saved content.
#[component]
pub fn RestrictedState(
    /// Short title, already localized.
    title: String,
    /// What is limited and what is not.
    body: String,
    /// When the limit resets, already localized.
    reset_hint: Option<String>,
    /// Optional link to plans.
    #[prop(optional, into)]
    action_href: Option<String>,
    /// Label of the plans link.
    #[prop(optional, into)]
    action_label: Option<String>,
) -> impl IntoView {
    let reset = reset_hint.map(|when| {
        view! {
            <p class="state__body data-small">{crate::i18n::t_args(
                crate::i18n::use_locale(),
                "library.restricted_reset",
                &[("when", &when)],
            )}</p>
        }
    });
    let action = action_href.zip(action_label).map(|(href, label)| {
        view! { <a class="button" href=href>{label}</a> }
    });
    view! {
        <div class="state state--restricted" role="status" data-testid="state-restricted">
            <Icon name=IconName::Lock/>
            <h2 class="state__title">{title}</h2>
            <p class="state__body">{body}</p>
            {reset}
            {action}
        </div>
    }
}
