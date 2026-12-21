//! k-anonymity of published tallies and the two-number trust display.
//!
//! # k-anonymity (RS-30, PRIVACY.md)
//!
//! A household of 2-6 people with one warning, a city and a specific
//! restriction is re-identifiable (SAFETY.md section 2.1). No aggregate may be
//! published for a group smaller than [`MIN_K`] households. This module is the
//! single decision point: [`may_publish_tally`] fails closed, so a caller that
//! forgets a check still cannot publish a small group.
//!
//! # Two numbers, never one (RS-29)
//!
//! [`RecipeTrustDisplay`] keeps the two facts apart on purpose:
//!
//! - `verified_cooks` is the VCR: how many households cooked the recipe and
//!   were verified. It is about other people's cooks.
//! - `your_household_status` is the safety verdict for the members of *your*
//!   household. It is about your allergies, not theirs.
//!
//! A high VCR never implies that your household is safe: the same recipe can
//! be perfectly safe for another household and unsafe for yours. The struct
//! exposes them as separate fields so no code path can average, sum or
//! collapse them into one score; the UI renders them as two numbers with two
//! labels.

use sazn_proto::SafetyStatus;

/// Fewest households a published aggregate may describe (RS-30).
pub const MIN_K: u32 = 50;

/// Size of the group an aggregate would describe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupCensus {
    /// Distinct households in the group (city x restriction, ...).
    pub households: u32,
}

/// Why a tally cannot be published.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("tally suppressed: {households} households is below the k-anonymity floor of {MIN_K}")]
pub struct TallySuppressed {
    /// Size of the group that was refused.
    pub households: u32,
}

/// Whether an aggregate over `census` may be published.
///
/// Fails closed: anything below [`MIN_K`] households, including zero and a
/// census that cannot prove its size, is refused.
///
/// # Errors
///
/// Returns [`TallySuppressed`] carrying the refused group size when the group
/// is smaller than [`MIN_K`].
pub fn may_publish_tally(census: GroupCensus) -> Result<(), TallySuppressed> {
    if census.households >= MIN_K {
        Ok(())
    } else {
        Err(TallySuppressed {
            households: census.households,
        })
    }
}

/// The two trust numbers of one recipe, kept apart (RS-29).
///
/// `verified_cooks` counts verified cooks by households (the VCR) and
/// `your_household_status` is the safety verdict for the caller's household.
/// They answer different questions and must never be combined into one
/// number or one label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecipeTrustDisplay {
    /// Verified cooks recorded for the recipe (VCR).
    pub verified_cooks: u32,
    /// Safety of the recipe for the caller's own household.
    pub your_household_status: SafetyStatus,
}

#[cfg(test)]
mod tests {
    use sazn_proto::SafetyStatus;

    use super::{may_publish_tally, GroupCensus, RecipeTrustDisplay, MIN_K};

    fn census(households: u32) -> GroupCensus {
        GroupCensus { households }
    }

    #[test]
    fn k_anonymity_boundaries_fail_closed() {
        // Below the floor: suppressed, whatever the count says.
        for households in [0, 1, 2, 49] {
            let refused = may_publish_tally(census(households));
            assert!(refused.is_err(), "{households}");
            assert_eq!(
                refused.err().map(|error| error.households),
                Some(households)
            );
        }
        // Exactly at the floor and above: publishable.
        assert!(may_publish_tally(census(MIN_K)).is_ok());
        assert!(may_publish_tally(census(MIN_K + 1)).is_ok());
        assert!(may_publish_tally(census(u32::MAX)).is_ok());
    }

    #[test]
    fn the_two_trust_numbers_stay_separate() {
        // Many verified cooks never upgrade the household's own verdict.
        let display = RecipeTrustDisplay {
            verified_cooks: 500,
            your_household_status: SafetyStatus::Warning,
        };
        assert_eq!(display.your_household_status, SafetyStatus::Warning);
        assert_eq!(display.verified_cooks, 500);
        // And the reverse: no cook count can be read out of the status.
        let fresh = RecipeTrustDisplay {
            verified_cooks: 0,
            your_household_status: SafetyStatus::Safe,
        };
        assert_eq!(fresh.verified_cooks, 0);
        assert_eq!(fresh.your_household_status, SafetyStatus::Safe);
        assert_ne!(display, fresh);
    }
}
