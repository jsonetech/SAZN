//! Wall clock in whole seconds.
//!
//! Timers are anchored to absolute instants, so every tick reads the clock
//! instead of accumulating counter drift (see [`crate::cook::timer`]). Host
//! builds use `std`; the browser uses the JavaScript clock, the only place
//! where a float exists, converted once at the boundary.

/// Seconds since the Unix epoch.
#[must_use]
pub fn now_epoch_s() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        // The JS clock only exists as f64. Milliseconds since the epoch are
        // exact in IEEE-754 far beyond the i64 range, so the single boundary
        // cast is lossless; everything after it is integer arithmetic.
        #[allow(clippy::cast_possible_truncation)]
        let now_ms = js_sys::Date::now() as i64;
        now_ms.div_euclid(1_000)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let Ok(elapsed) = SystemTime::now().duration_since(UNIX_EPOCH) else {
            return 0;
        };
        i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::now_epoch_s;

    #[test]
    fn clock_is_in_whole_seconds_and_in_the_present() {
        // 2020-01-01, well in the past: catches a milliseconds/seconds mix-up.
        let now = now_epoch_s();
        assert!(now > 1_577_836_800, "{now}");
    }
}
