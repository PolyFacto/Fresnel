//! Zone timestamps: a cheap tick counter, converted to nanoseconds at collection.
//!
//! A zone reads the time twice. On x86_64 the ticks are the CPU timestamp counter (`rdtsc`, about 5 ns),
//! where `Instant::now` costs about 30 ns on Windows (measured, December 2026). The timestamp counter must be
//! invariant (constant rate, synchronized across cores), as on every x86_64 CPU of the hardware targets
//! (ADR 0011). Elsewhere the ticks are the monotonic clock's nanoseconds.
//!
//! Ticks are converted with a rate measured against the monotonic clock, from an anchor taken when the first
//! thread registers to the time of the conversion: the longer the program runs, the more precise the rate.

use std::sync::OnceLock;
use std::time::Duration;

use crate::clock::{monotonic_nanos, saturating_nanos};

/// Minimum time between the anchor and any rate measurement, so that the rate is meaningful even when the
/// first frame is collected right after the first zone. Waited once, when the first thread registers.
const CALIBRATION_WINDOW: Duration = Duration::from_millis(1);

/// A tick count and the monotonic time read together.
#[derive(Clone, Copy, Debug)]
struct ClockPair {
    ticks: u64,
    nanos: u64,
}

impl ClockPair {
    fn now() -> Self {
        Self {
            ticks: read(),
            nanos: monotonic_nanos(),
        }
    }
}

/// Reference point of every conversion.
static ANCHOR: OnceLock<ClockPair> = OnceLock::new();

/// Takes the conversion anchor if it has not been taken yet. Called outside of zones, when a thread registers.
pub(crate) fn init_anchor() {
    ANCHOR.get_or_init(|| {
        let anchor = ClockPair::now();
        let window_nanos = saturating_nanos(CALIBRATION_WINDOW);
        while monotonic_nanos().saturating_sub(anchor.nanos) < window_nanos {
            std::hint::spin_loop();
        }
        anchor
    });
}

/// Current tick count.
#[cfg(target_arch = "x86_64")]
#[inline]
#[allow(
    unsafe_code,
    reason = "`rdtsc` is only exposed as an unsafe intrinsic; no allowlisted crate wraps it"
)]
pub(crate) fn read() -> u64 {
    // SAFETY: `rdtsc` is part of the x86_64 baseline instruction set; it reads a register and has no memory
    // effects.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// Current tick count.
#[cfg(not(target_arch = "x86_64"))]
#[inline]
pub(crate) fn read() -> u64 {
    monotonic_nanos()
}

/// Converts ticks to nanoseconds on the monotonic clock, with the rate measured when it was created.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TickScale {
    anchor: ClockPair,
    nanos_per_tick: f64,
}

impl TickScale {
    /// Measures the tick rate since the anchor. Before any thread has registered, converts with the current
    /// time as anchor and a rate of one nanosecond per tick: there are no ticks to convert yet.
    pub(crate) fn measure() -> Self {
        let now = ClockPair::now();
        let Some(&anchor) = ANCHOR.get() else {
            return Self {
                anchor: now,
                nanos_per_tick: 1.0,
            };
        };
        let elapsed_ticks = now.ticks.saturating_sub(anchor.ticks);
        let elapsed_nanos = now.nanos.saturating_sub(anchor.nanos);
        let nanos_per_tick = if elapsed_ticks == 0 {
            1.0
        } else {
            elapsed_nanos as f64 / elapsed_ticks as f64
        };
        Self {
            anchor,
            nanos_per_tick,
        }
    }

    /// Monotonic time of `ticks`, in nanoseconds.
    pub(crate) fn nanos_at(&self, ticks: u64) -> u64 {
        // Ticks read on another core just before the anchor may lie slightly before it.
        let ticks_since_anchor = ticks.wrapping_sub(self.anchor.ticks).cast_signed();
        let nanos_since_anchor = (ticks_since_anchor as f64 * self.nanos_per_tick) as i64;
        self.anchor.nanos.saturating_add_signed(nanos_since_anchor)
    }

    /// Length of `ticks`, in nanoseconds.
    pub(crate) fn nanos_in(&self, ticks: u64) -> u64 {
        (ticks as f64 * self.nanos_per_tick) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two ticks per nanosecond: a 2 GHz counter.
    const NANOS_PER_TICK: f64 = 0.5;
    const ANCHOR_TICKS: u64 = 1_000_000;
    const ANCHOR_NANOS: u64 = 5_000;

    fn scale() -> TickScale {
        TickScale {
            anchor: ClockPair {
                ticks: ANCHOR_TICKS,
                nanos: ANCHOR_NANOS,
            },
            nanos_per_tick: NANOS_PER_TICK,
        }
    }

    #[test]
    fn ticks_after_the_anchor_are_converted_with_the_rate() {
        assert_eq!(scale().nanos_at(ANCHOR_TICKS), ANCHOR_NANOS);
        assert_eq!(scale().nanos_at(ANCHOR_TICKS + 4_000), ANCHOR_NANOS + 2_000);
    }

    #[test]
    fn ticks_before_the_anchor_are_converted_backwards() {
        assert_eq!(scale().nanos_at(ANCHOR_TICKS - 4_000), ANCHOR_NANOS - 2_000);
    }

    #[test]
    fn durations_are_converted_with_the_rate() {
        assert_eq!(scale().nanos_in(3_000), 1_500);
    }

    #[test]
    fn measured_rate_converts_the_anchor_to_its_own_time() {
        init_anchor();
        let anchor = *ANCHOR.get().expect("the anchor was just taken");
        assert_eq!(TickScale::measure().nanos_at(anchor.ticks), anchor.nanos);
    }
}
