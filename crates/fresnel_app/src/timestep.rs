//! The fixed timestep: how many simulation ticks a frame runs, and where the display stands between two ticks.

use std::num::NonZeroU32;
use std::time::Duration;

/// Nanoseconds in a second.
const NANOS_PER_SEC: u32 = 1_000_000_000;

/// Splits the real time between frames into simulation ticks of fixed duration (ADR 0011).
///
/// Each frame, [`advance`](Self::advance) adds the frame's real duration to the time not simulated yet, and
/// says how many whole ticks fit in it. The rest carries over to the next frame, and its fraction of a tick is
/// the **interpolation factor** the presentation uses to draw between the last two simulated states.
///
/// Time is counted in integers, exactly: whatever the frame durations, one second of real time runs exactly
/// `tick_rate_hz` ticks, without drift over hours of play.
///
/// **Spiral of death**: when a frame lasts too long (the machine cannot keep up, or the process was
/// suspended), catching up would make the next frame longer still. A frame runs at most
/// `max_ticks_per_frame` ticks; the ticks beyond are dropped, and the game slows down instead of freezing.
///
/// ```
/// use std::num::NonZeroU32;
/// use std::time::Duration;
/// use fresnel_app::FixedTimestep;
///
/// let mut timestep = FixedTimestep::new(
///     NonZeroU32::new(50).expect("not zero"),
///     NonZeroU32::new(8).expect("not zero"),
/// );
/// // A 100 Hz display: one tick every other frame.
/// assert_eq!(timestep.advance(Duration::from_millis(10)).ticks, 0);
/// assert_eq!(timestep.advance(Duration::from_millis(10)).ticks, 1);
/// // A 1-second hitch: 50 ticks are due, 8 run.
/// let hitch = timestep.advance(Duration::from_secs(1));
/// assert_eq!((hitch.ticks, hitch.dropped_ticks), (8, 42));
/// ```
#[derive(Clone, Debug)]
pub struct FixedTimestep {
    tick_rate_hz: NonZeroU32,
    max_ticks_per_frame: NonZeroU32,
    /// Real time not simulated yet, in units of `1 / (tick_rate_hz × 10^9)` second: a tick is
    /// [`NANOS_PER_SEC`] units, whatever the rate. Below one tick between two calls of `advance`.
    pending: u64,
}

/// What a frame runs, as decided by [`FixedTimestep::advance`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSteps {
    /// Simulation ticks to run this frame, at most the timestep's `max_ticks_per_frame`.
    pub ticks: u32,
    /// Ticks that were due but dropped by the spiral-of-death clamp: the simulation fell behind real time by
    /// that many ticks.
    pub dropped_ticks: u64,
    /// How far real time stands between the last tick run and the next one, in `[0, 1)`: the presentation
    /// draws `previous + (current - previous) × interpolation`.
    pub interpolation: f32,
}

impl FixedTimestep {
    /// A timestep of `tick_rate_hz` ticks per second, running at most `max_ticks_per_frame` ticks per frame.
    #[must_use]
    pub fn new(tick_rate_hz: NonZeroU32, max_ticks_per_frame: NonZeroU32) -> Self {
        Self {
            tick_rate_hz,
            max_ticks_per_frame,
            pending: 0,
        }
    }

    /// Simulation ticks per second.
    #[must_use]
    pub fn tick_rate_hz(&self) -> NonZeroU32 {
        self.tick_rate_hz
    }

    /// Duration of a tick, in seconds.
    #[must_use]
    pub fn step_secs(&self) -> f32 {
        1.0 / self.tick_rate_hz.get() as f32
    }

    /// Adds `elapsed`, the real duration of the frame, and returns the ticks the frame runs.
    pub fn advance(&mut self, elapsed: Duration) -> FrameSteps {
        let one_tick = u128::from(NANOS_PER_SEC);
        // At most about 2^64 seconds times 2^32 hertz, plus a tick: far below `u128::MAX`.
        let pending =
            u128::from(self.pending) + elapsed.as_nanos() * u128::from(self.tick_rate_hz.get());
        let due = pending / one_tick;
        // Lossless: a remainder is below one tick, 10^9 units.
        self.pending = (pending % one_tick) as u64;
        let ticks = self.max_ticks_per_frame.get().min(saturating_u32(due));
        FrameSteps {
            ticks,
            dropped_ticks: u64::try_from(due - u128::from(ticks)).unwrap_or(u64::MAX),
            interpolation: self.interpolation(),
        }
    }

    /// The fraction of a tick not simulated yet, in `[0, 1)`.
    fn interpolation(&self) -> f32 {
        let fraction = (self.pending as f64 / f64::from(NANOS_PER_SEC)) as f32;
        // Rounding to `f32` can reach 1 for the last nanosecond of a tick.
        fraction.min(1.0_f32.next_down())
    }
}

/// `value`, or `u32::MAX` if it does not fit.
fn saturating_u32(value: u128) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tick rate of the tests, in hertz: 60, the most common, whose tick is not a whole number of nanoseconds.
    const TICK_RATE_HZ: u32 = 60;
    /// Tick cap of the tests.
    const MAX_TICKS_PER_FRAME: u32 = 8;
    /// Largest error tolerated on an interpolation factor.
    const INTERPOLATION_TOLERANCE: f32 = 1e-6;

    fn timestep() -> FixedTimestep {
        FixedTimestep::new(
            NonZeroU32::new(TICK_RATE_HZ).expect("not zero"),
            NonZeroU32::new(MAX_TICKS_PER_FRAME).expect("not zero"),
        )
    }

    /// The duration of a frame of a display refreshing at `rate_hz`, rounded to the nanosecond as a clock
    /// would measure it.
    fn frame_at(rate_hz: u32) -> Duration {
        Duration::from_secs(1) / rate_hz
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < INTERPOLATION_TOLERANCE,
            "{actual} is not {expected}"
        );
    }

    #[test]
    fn fast_frames_run_no_tick_and_advance_the_interpolation() {
        let mut timestep = timestep();
        let frame = Duration::from_secs(1) / (4 * TICK_RATE_HZ);
        for quarter in 1..4 {
            let steps = timestep.advance(frame);
            assert_eq!(steps.ticks, 0);
            assert_close(steps.interpolation, quarter as f32 / 4.0);
        }
    }

    #[test]
    fn slow_frames_run_several_ticks() {
        let mut timestep = timestep();
        // 30 Hz: two ticks of 60 Hz each frame, once the first frame's rounding has carried over.
        let ticks: Vec<u32> = (0..4)
            .map(|_| timestep.advance(frame_at(TICK_RATE_HZ / 2)).ticks)
            .collect();
        assert_eq!(ticks.iter().sum::<u32>(), 7);
        assert!(ticks.iter().all(|&ticks| (1..=2).contains(&ticks)));
    }

    #[test]
    fn a_second_of_frames_runs_exactly_the_tick_rate() {
        for display_hz in [30, 59, 60, 61, 144, 240, 1_000] {
            let mut timestep = timestep();
            let mut ticks = 0;
            let mut remaining = Duration::from_secs(1);
            while !remaining.is_zero() {
                let frame = frame_at(display_hz).min(remaining);
                ticks += timestep.advance(frame).ticks;
                remaining -= frame;
            }
            assert_eq!(ticks, TICK_RATE_HZ, "at {display_hz} Hz");
        }
    }

    #[test]
    fn a_frame_between_two_ticks_interpolates() {
        let mut timestep = timestep();
        let steps = timestep.advance(frame_at(TICK_RATE_HZ) * 5 / 2);
        assert_eq!(steps.ticks, 2);
        assert_close(steps.interpolation, 0.5);
    }

    #[test]
    fn a_zero_frame_runs_nothing() {
        let steps = timestep().advance(Duration::ZERO);
        assert_eq!(
            steps,
            FrameSteps {
                ticks: 0,
                dropped_ticks: 0,
                interpolation: 0.0
            }
        );
    }

    #[test]
    fn a_long_frame_is_clamped_and_the_late_ticks_are_dropped() {
        let mut timestep = timestep();
        let hitch = timestep.advance(Duration::from_secs(2));
        assert_eq!(hitch.ticks, MAX_TICKS_PER_FRAME);
        assert_eq!(
            hitch.dropped_ticks,
            u64::from(2 * TICK_RATE_HZ - MAX_TICKS_PER_FRAME)
        );
        // No backlog: the next frame runs only its own tick.
        let next = timestep.advance(frame_at(TICK_RATE_HZ) + Duration::from_nanos(1));
        assert_eq!((next.ticks, next.dropped_ticks), (1, 0));
    }

    #[test]
    fn an_endless_frame_saturates_instead_of_overflowing() {
        let steps = timestep().advance(Duration::MAX);
        assert_eq!(steps.ticks, MAX_TICKS_PER_FRAME);
        assert_eq!(steps.dropped_ticks, u64::MAX);
    }

    #[test]
    fn interpolation_stays_below_one() {
        // At 1 Hz, one nanosecond short of a tick: 0.999999999, which rounds to 1 as an `f32`.
        let mut timestep = FixedTimestep::new(NonZeroU32::MIN, NonZeroU32::MIN);
        let steps = timestep.advance(Duration::from_secs(1) - Duration::from_nanos(1));
        assert_eq!(steps.ticks, 0);
        assert!(steps.interpolation < 1.0);
    }
}
