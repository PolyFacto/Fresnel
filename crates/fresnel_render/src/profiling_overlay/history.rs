//! The times of the last frames: what the overlay's graph and its current, average and worst times show.

use std::collections::VecDeque;
use std::time::Duration;

use fresnel_core::profile::FrameProfile;

use crate::gpu_timer::GPU_FRAME_COUNTER;
use crate::renderer::ACQUIRE_ZONE;

/// Frames the history keeps: four seconds at 60 frames per second, one pixel of the font each in the graph.
pub(crate) const HISTORY_LEN: usize = 240;

/// Label of the thread the window's frames run on: the main thread, which the OS's event loop requires.
const MAIN_THREAD: &str = "main";
/// Zones of the main thread spent waiting rather than working: for the display (acquiring the frame's image,
/// with VSync on) and for the platform's frame limiter.
const WAIT_ZONES: [&str; 2] = [ACQUIRE_ZONE, "platform.frame_limit"];

/// Nanoseconds in a second.
const NANOS_PER_SEC: f64 = 1e9;

/// The times of one frame, in nanoseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FrameSample {
    /// Real time from the previous frame to this one.
    pub(crate) frame: u64,
    /// The main thread's work in the frame: its zones, waits excluded.
    pub(crate) cpu: u64,
    /// The GPU's work in the latest frame it measured; `None` without GPU timings.
    pub(crate) gpu: Option<u64>,
}

impl FrameSample {
    /// The times of the frame `profile` measured, which lasted `frame`.
    ///
    /// The CPU time is the main thread's outermost zones, without those that wait for the display or the
    /// frame limiter: with VSync on, the frame lasts as long as the display's refresh, whatever the work.
    pub(crate) fn of(profile: &FrameProfile, frame: Duration) -> Self {
        let cpu = profile
            .threads()
            .iter()
            .filter(|thread| thread.label() == MAIN_THREAD)
            .flat_map(|thread| thread.zones())
            .filter(|zone| zone.depth() == 0 && !WAIT_ZONES.contains(&zone.name()))
            .map(|zone| zone.duration_nanos())
            .sum();
        Self {
            frame: u64::try_from(frame.as_nanos()).unwrap_or(u64::MAX),
            cpu,
            gpu: profile.counter(GPU_FRAME_COUNTER),
        }
    }
}

/// Current, average and worst of a time over the history, in nanoseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stats {
    pub(crate) current: u64,
    pub(crate) average: u64,
    pub(crate) worst: u64,
}

/// The samples of the last [`HISTORY_LEN`] frames, from the oldest to the newest. Allocated once.
#[derive(Debug)]
pub(crate) struct FrameHistory {
    samples: VecDeque<FrameSample>,
}

impl FrameHistory {
    pub(crate) fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(HISTORY_LEN),
        }
    }

    /// Forgets every frame.
    pub(crate) fn clear(&mut self) {
        self.samples.clear();
    }

    /// Adds the newest frame, forgetting the oldest beyond [`HISTORY_LEN`].
    pub(crate) fn push(&mut self, sample: FrameSample) {
        if self.samples.len() == HISTORY_LEN {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }

    /// The frames kept, from the oldest to the newest.
    pub(crate) fn samples(&self) -> impl Iterator<Item = &FrameSample> {
        self.samples.iter()
    }

    /// Frames per second over the history: frames over the time they lasted; 0 before any time passed.
    pub(crate) fn frames_per_second(&self) -> f64 {
        let nanos: u64 = self.samples.iter().map(|sample| sample.frame).sum();
        if nanos == 0 {
            return 0.0;
        }
        self.samples.len() as f64 * NANOS_PER_SEC / nanos as f64
    }

    /// Stats of the time `time` gives, over the frames that have it; `None` if none has.
    pub(crate) fn stats(&self, time: impl Fn(&FrameSample) -> Option<u64>) -> Option<Stats> {
        let times = || self.samples.iter().filter_map(&time);
        let count = times().count() as u64;
        if count == 0 {
            return None;
        }
        Some(Stats {
            current: times().last().unwrap_or_default(),
            average: times().sum::<u64>() / count,
            worst: times().max().unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use fresnel_core::{profile_scope, profile_set};

    use super::*;
    use crate::profiling_overlay::test_profile::profile_of;

    /// Busy time of the test zones, long enough to be measured on any clock.
    const BUSY: Duration = Duration::from_millis(2);

    fn sample(frame: u64, gpu: Option<u64>) -> FrameSample {
        FrameSample {
            frame,
            cpu: frame / 2,
            gpu,
        }
    }

    #[test]
    fn the_cpu_time_is_the_main_threads_work_without_its_waits() {
        let profile = profile_of(MAIN_THREAD, || {
            {
                profile_scope!("test.work");
                std::thread::sleep(BUSY);
            }
            for wait in WAIT_ZONES {
                profile_scope!(wait);
                std::thread::sleep(BUSY);
            }
            profile_set!(GPU_FRAME_COUNTER, 7);
        });
        let sample = FrameSample::of(&profile, Duration::from_millis(16));
        // The test harness's own main thread may be in the profile too, without zones during the test.
        let work = profile
            .threads()
            .iter()
            .filter(|thread| thread.label() == MAIN_THREAD)
            .flat_map(|thread| thread.zones())
            .find(|zone| zone.name() == "test.work")
            .expect("the test's thread recorded its zone");
        assert_eq!(sample.cpu, work.duration_nanos());
        assert_eq!(sample.frame, 16_000_000);
        assert_eq!(sample.gpu, Some(7));
    }

    #[test]
    fn the_history_keeps_the_last_frames() {
        let mut history = FrameHistory::new();
        for frame in 0..HISTORY_LEN as u64 + 10 {
            history.push(sample(frame, None));
        }
        let frames: Vec<u64> = history.samples().map(|sample| sample.frame).collect();
        assert_eq!(frames.len(), HISTORY_LEN);
        assert_eq!(frames[0], 10);
        assert_eq!(frames.last(), Some(&(HISTORY_LEN as u64 + 9)));
        history.clear();
        assert_eq!(history.samples().count(), 0);
    }

    #[test]
    fn stats_give_the_current_average_and_worst() {
        let mut history = FrameHistory::new();
        for frame in [10, 40, 20, 30] {
            history.push(sample(frame, None));
        }
        assert_eq!(
            history.stats(|sample| Some(sample.frame)),
            Some(Stats {
                current: 30,
                average: 25,
                worst: 40,
            })
        );
    }

    #[test]
    fn frames_without_gpu_timings_are_left_out_of_its_stats() {
        let mut history = FrameHistory::new();
        assert_eq!(history.stats(|sample| sample.gpu), None);
        history.push(sample(10, Some(4)));
        history.push(sample(10, None));
        assert_eq!(
            history
                .stats(|sample| sample.gpu)
                .map(|stats| stats.current),
            Some(4)
        );
    }

    #[test]
    fn frames_per_second_count_the_frames_over_their_time() {
        let mut history = FrameHistory::new();
        assert_eq!(history.frames_per_second(), 0.0);
        for _ in 0..4 {
            history.push(sample(5_000_000, None));
        }
        assert!((history.frames_per_second() - 200.0).abs() < 1e-9);
    }
}
