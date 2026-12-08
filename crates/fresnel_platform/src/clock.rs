//! The real duration of each frame.

use std::time::{Duration, Instant};

/// Measures the real time between two frames, which the app turns into simulation ticks.
pub(crate) struct FrameClock {
    previous: Option<Instant>,
}

impl FrameClock {
    pub(crate) fn new() -> Self {
        Self { previous: None }
    }

    /// The time since the previous lap, and `now` becomes the start of the next one. The first lap lasts
    /// nothing: the first frame runs no tick, whatever time the window took to open.
    pub(crate) fn lap(&mut self, now: Instant) -> Duration {
        let elapsed = self.previous.map_or(Duration::ZERO, |previous| {
            now.saturating_duration_since(previous)
        });
        self.previous = Some(now);
        elapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Duration of a frame at 60 Hz.
    const FRAME: Duration = Duration::from_nanos(16_666_667);

    #[test]
    fn first_lap_lasts_nothing() {
        assert_eq!(FrameClock::new().lap(Instant::now()), Duration::ZERO);
    }

    #[test]
    fn laps_measure_the_time_between_frames() {
        let start = Instant::now();
        let mut clock = FrameClock::new();
        clock.lap(start);
        assert_eq!(clock.lap(start + FRAME), FRAME);
        assert_eq!(clock.lap(start + FRAME * 3), FRAME * 2);
    }

    #[test]
    fn lap_ending_before_it_started_lasts_nothing() {
        let start = Instant::now();
        let mut clock = FrameClock::new();
        clock.lap(start + FRAME);
        assert_eq!(clock.lap(start), Duration::ZERO);
    }
}
