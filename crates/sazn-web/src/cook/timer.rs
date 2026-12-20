//! Kitchen timers anchored to an absolute instant.
//!
//! A timer stores the instant it should ring instead of a decrementing
//! counter: browsers throttle intervals in background tabs, so subtracting one
//! second per tick accumulates drift. Reading the wall clock on every tick
//! cannot drift.
//!
//! Every value is an integer number of seconds (RS-04): no floats anywhere.

use sazn_core::num::Seconds;
use serde::{Deserialize, Serialize};

/// Lifecycle of one timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerState {
    /// Not running: shows [`CookTimer::paused_remaining_s`] (the full
    /// duration while idle).
    Paused,
    /// Counting down to [`CookTimer::ends_at_epoch_s`].
    Running,
    /// Reached zero; waits for a reset.
    Finished,
}

impl TimerState {
    /// Stable ASCII code used in `data-timer-state` and tests.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Paused => "paused",
            Self::Running => "running",
            Self::Finished => "finished",
        }
    }
}

/// One kitchen timer.
///
/// Timers of one session run concurrently and independently; the id is their
/// only identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookTimer {
    /// Stable id, unique within one session.
    pub id: u32,
    /// 0-based index of the step this timer belongs to.
    pub step_index: u32,
    /// Full duration.
    pub duration_s: Seconds,
    /// Whole seconds left when paused; also what a resume counts from.
    pub paused_remaining_s: Seconds,
    /// Instant the timer rings when running, seconds since the Unix epoch.
    pub ends_at_epoch_s: i64,
    /// Lifecycle state.
    pub state: TimerState,
}

impl CookTimer {
    /// Creates an idle timer with the full duration remaining.
    #[must_use]
    pub fn new(id: u32, step_index: u32, duration: Seconds) -> Self {
        Self {
            id,
            step_index,
            duration_s: duration,
            paused_remaining_s: duration,
            ends_at_epoch_s: 0,
            state: TimerState::Paused,
        }
    }

    /// Whole seconds left at `now_epoch_s`, never negative.
    #[must_use]
    pub fn remaining_s(&self, now_epoch_s: i64) -> Seconds {
        match self.state {
            TimerState::Running => {
                let left = self.ends_at_epoch_s.saturating_sub(now_epoch_s).max(0);
                Seconds::new(u32::try_from(left).unwrap_or(u32::MAX))
            }
            TimerState::Paused => self.paused_remaining_s,
            TimerState::Finished => Seconds::new(0),
        }
    }

    /// Starts, or resumes from the remaining seconds. A finished timer
    /// restarts from its full duration.
    pub fn start(&mut self, now_epoch_s: i64) {
        if self.state == TimerState::Finished {
            self.reset();
        }
        let remaining = i64::from(self.paused_remaining_s.value());
        self.ends_at_epoch_s = now_epoch_s.saturating_add(remaining);
        self.state = TimerState::Running;
    }

    /// Pauses a running timer, freezing the remaining seconds.
    pub fn pause(&mut self, now_epoch_s: i64) {
        if self.state != TimerState::Running {
            return;
        }
        self.paused_remaining_s = self.remaining_s(now_epoch_s);
        self.state = TimerState::Paused;
    }

    /// Starts a paused timer or pauses a running one.
    pub fn toggle(&mut self, now_epoch_s: i64) {
        if self.state == TimerState::Running {
            self.pause(now_epoch_s);
        } else {
            self.start(now_epoch_s);
        }
    }

    /// Back to the full duration, paused.
    pub fn reset(&mut self) {
        self.paused_remaining_s = self.duration_s;
        self.ends_at_epoch_s = 0;
        self.state = TimerState::Paused;
    }

    /// Marks the timer finished once its instant passed.
    ///
    /// Returns `true` only on the tick that transitions it, so the caller can
    /// announce it exactly once.
    pub fn tick(&mut self, now_epoch_s: i64) -> bool {
        if self.state == TimerState::Running && now_epoch_s >= self.ends_at_epoch_s {
            self.paused_remaining_s = Seconds::new(0);
            self.state = TimerState::Finished;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::num::Seconds;

    use super::{CookTimer, TimerState};

    #[test]
    fn running_timer_counts_down_from_absolute_time() {
        let mut timer = CookTimer::new(0, 0, Seconds::new(300));
        assert_eq!(timer.remaining_s(0), Seconds::new(300));
        timer.start(1_000);
        assert_eq!(timer.state, TimerState::Running);
        assert_eq!(timer.remaining_s(1_060), Seconds::new(240));
        assert_eq!(timer.remaining_s(1_300), Seconds::new(0));
        // Never negative, even long after the instant passed.
        assert_eq!(timer.remaining_s(9_999), Seconds::new(0));
    }

    #[test]
    fn pause_freezes_and_resume_continues() {
        let mut timer = CookTimer::new(0, 0, Seconds::new(300));
        timer.start(1_000);
        timer.pause(1_100);
        assert_eq!(timer.state, TimerState::Paused);
        assert_eq!(timer.paused_remaining_s, Seconds::new(200));
        // Time passing while paused does not consume it.
        assert_eq!(timer.remaining_s(5_000), Seconds::new(200));
        timer.start(5_000);
        assert_eq!(timer.remaining_s(5_050), Seconds::new(150));
    }

    #[test]
    fn reset_restores_the_full_duration() {
        let mut timer = CookTimer::new(0, 0, Seconds::new(90));
        timer.start(10);
        timer.tick(100);
        assert_eq!(timer.state, TimerState::Finished);
        timer.reset();
        assert_eq!(timer.state, TimerState::Paused);
        assert_eq!(timer.remaining_s(0), Seconds::new(90));
    }

    #[test]
    fn tick_finishes_exactly_once() {
        let mut timer = CookTimer::new(0, 0, Seconds::new(300));
        timer.start(100);
        assert!(!timer.tick(399));
        assert!(timer.tick(400));
        assert_eq!(timer.state, TimerState::Finished);
        assert!(!timer.tick(401));
    }

    #[test]
    fn three_timers_run_concurrently_and_independently() {
        let mut timers = vec![
            CookTimer::new(0, 0, Seconds::new(300)),
            CookTimer::new(1, 1, Seconds::new(600)),
            CookTimer::new(2, 2, Seconds::new(90)),
        ];
        for timer in &mut timers {
            timer.start(1_000);
        }
        assert_eq!(
            timers
                .iter()
                .map(|t| t.remaining_s(1_050))
                .collect::<Vec<_>>(),
            vec![Seconds::new(250), Seconds::new(550), Seconds::new(40)]
        );
        let mut finished: Vec<u32> = Vec::new();
        for timer in &mut timers {
            if timer.tick(1_090) {
                finished.push(timer.id);
            }
        }
        assert_eq!(finished, vec![2]);
        // Pausing one does not touch the others.
        if let Some(timer) = timers.first_mut() {
            timer.pause(1_090);
        }
        assert_eq!(timers.first().map(|t| t.state), Some(TimerState::Paused));
        assert_eq!(timers.get(1).map(|t| t.state), Some(TimerState::Running));
    }

    #[test]
    fn ticking_never_changes_the_duration() {
        let mut timer = CookTimer::new(0, 0, Seconds::new(300));
        timer.start(10);
        for now in 10..=310 {
            timer.tick(now);
        }
        assert_eq!(timer.state, TimerState::Finished);
        assert_eq!(timer.duration_s, Seconds::new(300));
        assert_eq!(timer.remaining_s(310), Seconds::new(0));
    }
}
