//! The fixed step: how many ticks each frame runs, and how far the frame is between two ticks.

use std::time::Duration;

use fresnel_ecs::TICK_DURATION;

/// The longest time one frame adds to the simulation.
///
/// After a longer frame, such as a pause in a debugger or a window dragged by the player, the
/// game slows down instead of running many ticks to catch up: those ticks would take time
/// themselves, and the next frame would be longer still.
pub(crate) const MAX_FRAME_TIME: Duration = Duration::from_millis(250);

/// Turns the time of each frame into a number of fixed ticks to run.
///
/// The time that does not make a whole tick waits for the next frames: over many frames, the
/// simulation runs [`TICK_RATE_HZ`](fresnel_ecs::TICK_RATE_HZ) ticks per second, whatever the
/// rate of the screen.
#[derive(Debug, Default)]
pub(crate) struct FixedStep {
    /// The time not simulated yet, always shorter than a tick between two frames.
    pending: Duration,
}

impl FixedStep {
    /// Adds the time `elapsed` since the previous frame, at most [`MAX_FRAME_TIME`], and returns
    /// the number of ticks to run.
    pub(crate) fn advance(&mut self, elapsed: Duration) -> u32 {
        self.pending += elapsed.min(MAX_FRAME_TIME);
        let mut ticks = 0;
        while self.pending >= TICK_DURATION {
            self.pending -= TICK_DURATION;
            ticks += 1;
        }
        ticks
    }

    /// How far the frame is between the last tick and the next one: from `0.0`, on the last
    /// tick, to below `1.0`, just before the next one.
    pub(crate) fn alpha(&self) -> f32 {
        self.pending.as_secs_f32() / TICK_DURATION.as_secs_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPSILON: f32 = 1e-4;

    #[test]
    fn a_frame_shorter_than_a_tick_runs_none() {
        let mut step = FixedStep::default();
        assert_eq!(step.advance(TICK_DURATION / 2), 0);
        assert!((step.alpha() - 0.5).abs() < EPSILON);
    }

    #[test]
    fn the_time_left_over_waits_for_the_next_frames() {
        let mut step = FixedStep::default();
        assert_eq!(step.advance(TICK_DURATION * 5 / 2), 2);
        assert!((step.alpha() - 0.5).abs() < EPSILON);
        assert_eq!(step.advance(TICK_DURATION / 2), 1);
        assert!(step.alpha() < EPSILON);
    }

    #[test]
    fn one_second_runs_the_tick_rate() {
        let mut step = FixedStep::default();
        let frame = Duration::from_secs(1) / 144;
        let ticks: u32 = (0..144).map(|_| step.advance(frame)).sum();
        // The frames add up to a hair under one second: the last tick may wait for the next one.
        assert!((59..=60).contains(&ticks), "{ticks} ticks");
    }

    #[test]
    fn a_long_frame_runs_at_most_the_ticks_of_max_frame_time() {
        let mut step = FixedStep::default();
        let ticks = step.advance(Duration::from_secs(10));
        assert_eq!(ticks, step_ticks(MAX_FRAME_TIME));
    }

    /// The whole ticks in `time`.
    fn step_ticks(time: Duration) -> u32 {
        u32::try_from(time.as_nanos() / TICK_DURATION.as_nanos()).unwrap()
    }
}
