//! The three-state safety verdict: a closed enum, never a string.

use serde::{Deserialize, Serialize};

/// Outcome of a safety evaluation for one member.
///
/// Closed on purpose: every consumer matches all three variants, so a new
/// state would break compilation instead of falling through a defensive
/// `else` (SAFETY.md §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyStatus {
    /// Verified: every ingredient resolved and confident, no restriction conflict.
    Safe,
    /// A restriction conflict or declared traces: the recipe is not for this
    /// member as-is.
    Warning,
    /// Not verifiable: no ingredients, an unresolved ingredient, a confidence
    /// below the threshold, or a stale evaluation.
    Unknown,
}

impl SafetyStatus {
    /// Stable ASCII code for i18n keys and logs.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Warning => "warning",
            Self::Unknown => "unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SafetyStatus;

    #[test]
    fn codes_are_stable_and_distinct() {
        let cases = [
            (SafetyStatus::Safe, "safe"),
            (SafetyStatus::Warning, "warning"),
            (SafetyStatus::Unknown, "unknown"),
        ];
        for (status, code) in cases {
            assert_eq!(status.code(), code);
        }
    }
}
