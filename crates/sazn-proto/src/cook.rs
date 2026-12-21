//! Client-safe cook-session DTOs.
//!
//! Cook Mode runs offline in the client (DESIGN A.3.3) and the server now
//! persists the session so `completed` and `feedback_present` become server
//! facts instead of client assertions. These are the wire shapes both sides
//! use: integer-only (RS-04), with no secret and no safety data in them.
//!
//! The recipe reference is the canonical UUID text of `recipes.id`, like the
//! review reference: `sazn-core`'s numeric `RecipeId` has not converged with
//! the server id yet.

use alloc::string::String;
use alloc::vec::Vec;

use sazn_core::num::Seconds;
use serde::{Deserialize, Serialize};

/// Lifecycle of one cook timer, as the client reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerPhase {
    /// Stopped: counts what [`CookSessionTimer::paused_remaining_s`] holds.
    Paused,
    /// Counting down to [`CookSessionTimer::ends_at_epoch_s`].
    Running,
    /// Reached zero.
    Finished,
}

/// One timer of a cook session.
///
/// Mirrors the client's kitchen timer with integer fields only: the instant
/// it rings, not a decrementing counter, so a resumed cook keeps counting
/// from absolute time (DESIGN A.3.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookSessionTimer {
    /// Stable id, unique within the session.
    pub id: u32,
    /// 0-based index of the step the timer belongs to.
    pub step_index: u32,
    /// Full duration.
    pub duration_s: Seconds,
    /// Whole seconds left while paused.
    pub paused_remaining_s: Seconds,
    /// Instant it rings when running, seconds since the Unix epoch.
    pub ends_at_epoch_s: i64,
    /// Lifecycle state.
    pub state: TimerPhase,
}

/// Opens (or resumes) the cook of one recipe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookSessionStartRequest {
    /// Server recipe UUID as text.
    pub recipe_id: String,
}

/// Replaces the recorded progress of the open cook.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookSessionProgressRequest {
    /// 0-based current step.
    pub step_index: u32,
    /// Indexes of the checklist entries marked as prepared.
    #[serde(default)]
    pub checked_steps: Vec<u32>,
    /// Timer state, including the absolute instants.
    #[serde(default)]
    pub timers: Vec<CookSessionTimer>,
}

/// Records the household feedback of a cook.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookSessionFeedbackRequest {
    /// Rating in centi-stars (`100` = one star, `500` = five).
    pub rating_centi: u16,
}

/// Server view of one cook session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookSessionView {
    /// Session UUID as text.
    pub id: String,
    /// Recipe UUID as text.
    pub recipe_id: String,
    /// 0-based current step.
    pub step_index: u32,
    /// Indexes of the checklist entries marked as prepared.
    pub checked_steps: Vec<u32>,
    /// Timer state at the last write.
    pub timers: Vec<CookSessionTimer>,
    /// When the server accepted the completion, if it did.
    pub completed_at_epoch_s: Option<i64>,
    /// Whether feedback was recorded.
    pub feedback_present: bool,
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::ToString;
    use alloc::vec;
    use alloc::vec::Vec;

    use sazn_core::num::Seconds;

    use super::{
        CookSessionFeedbackRequest, CookSessionProgressRequest, CookSessionTimer, CookSessionView,
        TimerPhase,
    };

    fn timer() -> CookSessionTimer {
        CookSessionTimer {
            id: 0,
            step_index: 2,
            duration_s: Seconds::new(300),
            paused_remaining_s: Seconds::new(200),
            ends_at_epoch_s: 1_700_000_300,
            state: TimerPhase::Running,
        }
    }

    #[test]
    fn progress_round_trips_with_integers_only() {
        let request = CookSessionProgressRequest {
            step_index: 2,
            checked_steps: vec![0, 3],
            timers: vec![timer()],
        };
        let json = serde_json::to_string(&request);
        let Ok(json) = json else { return };
        // No floats on the wire (RS-04).
        assert!(!json.contains('.'), "{json}");
        assert_eq!(
            serde_json::from_str::<CookSessionProgressRequest>(&json).ok(),
            Some(request)
        );
    }

    #[test]
    fn progress_fields_default_to_empty() {
        let request = serde_json::from_str::<CookSessionProgressRequest>(r#"{"step_index":1}"#);
        assert_eq!(
            request.ok(),
            Some(CookSessionProgressRequest {
                step_index: 1,
                checked_steps: Vec::new(),
                timers: Vec::new(),
            })
        );
    }

    #[test]
    fn timer_phases_are_snake_case_strings() {
        let json = serde_json::to_string(&timer());
        let Ok(json) = json else { return };
        assert!(json.contains("\"state\":\"running\""), "{json}");
        for (phase, code) in [
            (TimerPhase::Paused, "paused"),
            (TimerPhase::Running, "running"),
            (TimerPhase::Finished, "finished"),
        ] {
            assert_eq!(
                serde_json::to_string(&phase).ok(),
                Some(format!("\"{code}\""))
            );
        }
    }

    #[test]
    fn a_view_round_trips() {
        let view = CookSessionView {
            id: "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f60".to_string(),
            recipe_id: "8f14e45f-ceea-467f-8d1a-1b2c3d4e5f61".to_string(),
            step_index: 1,
            checked_steps: vec![2],
            timers: vec![timer()],
            completed_at_epoch_s: Some(1_700_000_000),
            feedback_present: true,
        };
        let json = serde_json::to_string(&view);
        let Ok(json) = json else { return };
        assert_eq!(
            serde_json::from_str::<CookSessionView>(&json).ok(),
            Some(view)
        );
    }

    #[test]
    fn feedback_rating_is_a_plain_integer() {
        let request = CookSessionFeedbackRequest { rating_centi: 450 };
        assert_eq!(
            serde_json::to_string(&request).ok(),
            Some("{\"rating_centi\":450}".to_string())
        );
    }
}
