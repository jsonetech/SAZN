//! Theme selection: light, dark or high contrast (RS-D03/04/08).
//!
//! The theme is provided through Leptos context and applied as
//! `data-theme` on the root element, which is what `tokens.css` keys off.

use leptos::prelude::use_context;

/// Visual theme, applied as `data-theme` on the root element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Theme {
    /// Warm paper surfaces (default).
    #[default]
    Light,
    /// Warm charcoal for the night kitchen.
    Dark,
    /// Maximum contrast: doubled borders, no shadows.
    HighContrast,
}

impl Theme {
    /// Every theme, in switcher order.
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::HighContrast];

    /// Value of the `data-theme` attribute.
    #[must_use]
    pub const fn attr(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::HighContrast => "hc",
        }
    }

    /// i18n key naming the theme.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Light => "theme.light",
            Self::Dark => "theme.dark",
            Self::HighContrast => "theme.hc",
        }
    }

    /// Parses a query or cookie value, falling back to light.
    #[must_use]
    pub fn from_attr(value: &str) -> Self {
        match value {
            "dark" => Self::Dark,
            "hc" => Self::HighContrast,
            _ => Self::Light,
        }
    }
}

/// Reads the theme from Leptos context, defaulting to light.
#[must_use]
pub fn use_theme() -> Theme {
    use_context::<Theme>().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::Theme;

    #[test]
    fn theme_attributes_round_trip() {
        for theme in Theme::ALL {
            assert_eq!(Theme::from_attr(theme.attr()), theme);
        }
        assert_eq!(Theme::from_attr("neon"), Theme::Light);
        assert_eq!(Theme::default(), Theme::Light);
    }

    #[test]
    fn the_three_themes_have_distinct_attributes() {
        let attrs = ["light", "dark", "hc"];
        for (theme, attr) in Theme::ALL.into_iter().zip(attrs) {
            assert_eq!(theme.attr(), attr);
        }
    }
}
