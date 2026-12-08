//! How often visible frames run: VSync and the frame rate limit.

use std::fmt;
use std::num::NonZeroU32;
use std::thread;
use std::time::{Duration, Instant};

use fresnel_core::profile_scope;
use fresnel_ecs::Resource;

/// What remains of the wait for the next frame when the limiter stops sleeping and starts spinning: the OS may
/// wake a sleeping thread this late (Windows' high-resolution timers, Linux's timer slack), which would make
/// the frame rate fall below the limit.
const SPIN_MARGIN: Duration = Duration::from_millis(1);

/// How often visible frames run, a resource: the presentation (a settings menu) changes it, and the runner
/// applies the change after the frame.
///
/// VSync and the limit combine: with VSync on and a limit below the display's refresh rate, frames run at the
/// limit and never tear. While the window is hidden, frames run at a fixed 60 Hz pace whatever these settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FramePacing {
    /// Whether frames wait for the display's refresh: no tearing, and no frame drawn that the display could not
    /// show. Off, frames show as soon as they are drawn, as fast as the GPU goes (or up to the limit).
    pub is_vsync_enabled: bool,
    /// The most frames per second the game runs while visible, or `None` for no limit.
    pub max_frame_rate: Option<NonZeroU32>,
}

impl Resource for FramePacing {}

impl Default for FramePacing {
    /// VSync on, no limit: what players expect at first launch.
    fn default() -> Self {
        Self {
            is_vsync_enabled: true,
            max_frame_rate: None,
        }
    }
}

impl fmt::Display for FramePacing {
    /// As logs show it: `VSync on, no limit`, `VSync off, at most 144 FPS`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let vsync = if self.is_vsync_enabled { "on" } else { "off" };
        match self.max_frame_rate {
            Some(rate) => write!(f, "VSync {vsync}, at most {rate} FPS"),
            None => write!(f, "VSync {vsync}, no limit"),
        }
    }
}

/// Waits before each visible frame so that frames run no faster than [`FramePacing::max_frame_rate`].
///
/// The wait comes before the frame starts, not between the simulation and the display: the frame then shows a
/// game state as fresh as possible, which keeps input latency down.
pub(crate) struct FrameLimiter {
    /// Time between two frame starts at the limit; `None` without limit.
    interval: Option<Duration>,
    /// When the previous frame started.
    previous_start: Option<Instant>,
}

impl FrameLimiter {
    pub(crate) fn new(max_frame_rate: Option<NonZeroU32>) -> Self {
        let mut limiter = Self {
            interval: None,
            previous_start: None,
        };
        limiter.set_max_frame_rate(max_frame_rate);
        limiter
    }

    pub(crate) fn set_max_frame_rate(&mut self, max_frame_rate: Option<NonZeroU32>) {
        self.interval = max_frame_rate.map(|rate| Duration::from_secs(1) / rate.get());
    }

    /// Waits until the next frame may start.
    pub(crate) fn wait(&mut self) {
        if let Some(start) = self.next_start(Instant::now()) {
            profile_scope!("platform.frame_limit");
            wait_until(start);
        }
    }

    /// When the next frame starts, given that it is `now`: one interval after the previous start, or `now` if
    /// that time has passed (a slow frame is not followed by a burst of quick ones to catch up). Returns `None`
    /// if the frame may start at once.
    fn next_start(&mut self, now: Instant) -> Option<Instant> {
        let start = self
            .interval
            .zip(self.previous_start)
            .map_or(now, |(interval, previous)| (previous + interval).max(now));
        self.previous_start = Some(start);
        (start > now).then_some(start)
    }
}

/// Blocks the thread until `deadline`: sleeps until [`SPIN_MARGIN`] before it, then spins, yielding the core to
/// other threads, for the precision the OS's sleep lacks.
fn wait_until(deadline: Instant) {
    let now = Instant::now();
    if let Some(sleep) = deadline
        .checked_duration_since(now)
        .and_then(|remaining| remaining.checked_sub(SPIN_MARGIN))
    {
        thread::sleep(sleep);
    }
    while Instant::now() < deadline {
        thread::yield_now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A limit of 100 frames per second: 10 ms between frame starts.
    const RATE: NonZeroU32 = NonZeroU32::new(100).expect("not zero");
    /// Time between two frame starts at [`RATE`].
    const INTERVAL: Duration = Duration::from_millis(10);

    #[test]
    fn without_limit_frames_start_at_once() {
        let start = Instant::now();
        let mut limiter = FrameLimiter::new(None);
        assert_eq!(limiter.next_start(start), None);
        assert_eq!(limiter.next_start(start + Duration::from_micros(1)), None);
    }

    #[test]
    fn first_frame_starts_at_once() {
        assert_eq!(
            FrameLimiter::new(Some(RATE)).next_start(Instant::now()),
            None
        );
    }

    #[test]
    fn quick_frame_waits_for_the_interval() {
        let start = Instant::now();
        let mut limiter = FrameLimiter::new(Some(RATE));
        limiter.next_start(start);
        assert_eq!(
            limiter.next_start(start + Duration::from_millis(3)),
            Some(start + INTERVAL)
        );
    }

    #[test]
    fn frames_keep_the_rate_without_drifting() {
        // Each frame is reported a little after its start, as a wait that ends late would.
        let start = Instant::now();
        let late = Duration::from_micros(200);
        let mut limiter = FrameLimiter::new(Some(RATE));
        limiter.next_start(start);
        for frame in 1..=5 {
            assert_eq!(
                limiter.next_start(start + INTERVAL * (frame - 1) + late),
                Some(start + INTERVAL * frame)
            );
        }
    }

    #[test]
    fn slow_frame_is_not_followed_by_a_burst() {
        let start = Instant::now();
        let mut limiter = FrameLimiter::new(Some(RATE));
        limiter.next_start(start);
        // The frame took three intervals: the next one starts at once, the one after a whole interval later.
        let slow_end = start + INTERVAL * 3;
        assert_eq!(limiter.next_start(slow_end), None);
        assert_eq!(
            limiter.next_start(slow_end + Duration::from_millis(1)),
            Some(slow_end + INTERVAL)
        );
    }

    #[test]
    fn removing_the_limit_stops_waiting() {
        let start = Instant::now();
        let mut limiter = FrameLimiter::new(Some(RATE));
        limiter.next_start(start);
        limiter.set_max_frame_rate(None);
        assert_eq!(limiter.next_start(start + Duration::from_millis(1)), None);
    }

    #[test]
    fn default_pacing_is_vsync_without_limit() {
        assert_eq!(
            FramePacing::default(),
            FramePacing {
                is_vsync_enabled: true,
                max_frame_rate: None
            }
        );
    }
}
