//! Public client configuration. None of this is secret.

/// Product name shown in the UI.
pub const APP_NAME: &str = "SAZN";

/// Locale used when the user has no stored preference.
pub const DEFAULT_LOCALE: &str = "es";

/// Locales the client ships translations for.
pub const LOCALES: [&str; 3] = ["es", "ca", "en"];

/// The only unit system the client displays.
pub const UNITS: &str = "metric";

/// Freshness window of a cached verdict, in days. Past it, the UI shows
/// `Unknown`, never `Safe`.
pub const MAX_VERDICT_AGE_DAYS: u16 = 7;

/// Days a deleted recipe stays in the trash.
pub const TRASH_RETENTION_DAYS: u16 = 30;

/// Backend base URL injected at build time, defaulting to local development.
#[must_use]
pub fn backend_base_url() -> &'static str {
    option_env!("SAZN_BACKEND_URL").unwrap_or("http://127.0.0.1:3000")
}

#[cfg(test)]
mod tests {
    use super::{backend_base_url, DEFAULT_LOCALE, LOCALES, MAX_VERDICT_AGE_DAYS};

    #[test]
    fn spanish_is_the_default_and_is_supported() {
        assert!(LOCALES.contains(&DEFAULT_LOCALE));
    }

    #[test]
    fn verdicts_expire_within_a_week() {
        assert_eq!(MAX_VERDICT_AGE_DAYS, 7);
    }

    #[test]
    fn backend_url_has_a_local_default() {
        if option_env!("SAZN_BACKEND_URL").is_none() {
            assert_eq!(backend_base_url(), "http://127.0.0.1:3000");
        }
    }
}
