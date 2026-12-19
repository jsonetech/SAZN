//! The six UI states every screen covers (BLUEPRINT §9).
//!
//! A screen always renders one of these, with cached content where the state
//! allows it: offline and plan-restricted screens never hide what is saved.

/// State of one screen, independent of its content.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ScreenState {
    /// Skeleton while data loads; never a spinner over content.
    Loading,
    /// No data, with a useful next action.
    Empty,
    /// The normal case.
    #[default]
    Content,
    /// Something failed; retry is offered.
    Error,
    /// No connection; cached content may still be shown.
    Offline,
    /// Plan or quota limit; saved content is never blocked.
    Restricted {
        /// When the limit resets, already localized.
        reset_hint: Option<String>,
    },
}

impl ScreenState {
    /// One instance of each of the six states, for tests and stories.
    #[must_use]
    pub fn all() -> Vec<Self> {
        vec![
            Self::Loading,
            Self::Empty,
            Self::Content,
            Self::Error,
            Self::Offline,
            Self::Restricted { reset_hint: None },
        ]
    }

    /// Stable ASCII code used in `data-state` and tests.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Empty => "empty",
            Self::Content => "content",
            Self::Error => "error",
            Self::Offline => "offline",
            Self::Restricted { .. } => "restricted",
        }
    }

    /// Whether cached content may still be rendered in this state.
    #[must_use]
    pub const fn shows_cached_content(&self) -> bool {
        matches!(
            self,
            Self::Content | Self::Offline | Self::Restricted { .. }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::ScreenState;

    #[test]
    fn there_are_exactly_six_states_with_distinct_codes() {
        let states = ScreenState::all();
        assert_eq!(states.len(), 6);
        let codes: Vec<&str> = states.iter().map(ScreenState::code).collect();
        let unique: std::collections::BTreeSet<&str> = codes.iter().copied().collect();
        assert_eq!(unique.len(), 6);
    }

    #[test]
    fn cached_content_survives_offline_and_restriction() {
        assert!(ScreenState::Content.shows_cached_content());
        assert!(ScreenState::Offline.shows_cached_content());
        assert!(ScreenState::Restricted { reset_hint: None }.shows_cached_content());
        assert!(!ScreenState::Loading.shows_cached_content());
        assert!(!ScreenState::Error.shows_cached_content());
        assert!(!ScreenState::Empty.shows_cached_content());
    }
}
