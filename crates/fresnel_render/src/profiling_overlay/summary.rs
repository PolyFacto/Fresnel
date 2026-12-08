//! What the overlay's text shows: the frame's times, the costliest CPU zones, the GPU passes and the counters,
//! averaged per frame over the frames since the previous refresh.
//!
//! Text that changed every frame could not be read: the overlay sums the frames' profiles, then refreshes the
//! [`Report`] a few times per second.

use fresnel_core::profile::FrameProfile;

use super::OVERLAY;
use super::history::{FrameHistory, Stats};

/// CPU zones the report lists: the costliest.
const TOP_ZONES: usize = 8;

/// A zone, a pass or a counter, and its average per frame: nanoseconds for zones and passes, the counter's
/// value for counters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Entry {
    pub(crate) name: &'static str,
    pub(crate) per_frame: f64,
}

/// What the overlay's text shows, refreshed a few times per second.
#[derive(Debug, Default)]
pub(crate) struct Report {
    pub(crate) frames_per_second: f64,
    /// Real time between frames.
    pub(crate) frame: Stats,
    /// The main thread's work.
    pub(crate) cpu: Stats,
    /// `None` without GPU timings.
    pub(crate) gpu: Option<Stats>,
    /// The costliest zones of every thread, from the costliest; a zone's time includes its children's.
    pub(crate) cpu_zones: Vec<Entry>,
    /// The GPU's passes, in the order they ran.
    pub(crate) gpu_passes: Vec<Entry>,
    /// Every counter, by name.
    pub(crate) counters: Vec<Entry>,
    /// The overlay's own cost, nanoseconds per frame: its CPU zones, and its GPU pass (`None` without GPU
    /// timings).
    pub(crate) overlay_cpu: f64,
    pub(crate) overlay_gpu: Option<f64>,
}

/// The average per frame of the entry `name` among `entries`.
fn find(entries: &[Entry], name: &str) -> Option<f64> {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| entry.per_frame)
}

/// Sums of values by name, in the order the names first came.
#[derive(Debug, Default)]
struct Totals(Vec<(&'static str, u64)>);

impl Totals {
    fn add(&mut self, name: &'static str, value: u64) {
        match self.0.iter_mut().find(|(known, _)| *known == name) {
            Some((_, total)) => *total = total.saturating_add(value),
            None => self.0.push((name, value)),
        }
    }

    /// Replaces `entries` with the totals averaged over `frames`, then restarts from zero (keeping the names'
    /// order for the next ones).
    fn drain_into(&mut self, entries: &mut Vec<Entry>, frames: u32) {
        entries.clear();
        entries.extend(self.0.iter().map(|&(name, total)| Entry {
            name,
            per_frame: total as f64 / f64::from(frames),
        }));
        for (_, total) in &mut self.0 {
            *total = 0;
        }
    }
}

/// The profiles summed since the previous refresh, and the report they last made. Its buffers are kept from
/// one refresh to the next.
#[derive(Debug, Default)]
pub(crate) struct Summary {
    frames: u32,
    cpu_zones: Totals,
    gpu_passes: Totals,
    counters: Totals,
    /// Every CPU zone at the last refresh, before the costliest are kept.
    all_cpu_zones: Vec<Entry>,
    report: Report,
}

impl Summary {
    /// The report of the last refresh.
    pub(crate) fn report(&self) -> &Report {
        &self.report
    }

    /// Forgets the profiles summed and the report.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Adds a frame's profile.
    pub(crate) fn add(&mut self, profile: &FrameProfile) {
        self.frames += 1;
        let zones = profile.threads().iter().flat_map(|thread| thread.zones());
        for zone in zones {
            self.cpu_zones.add(zone.name(), zone.duration_nanos());
        }
        for pass in profile.gpu_zones() {
            self.gpu_passes.add(pass.name(), pass.duration_nanos());
        }
        for counter in profile.counters() {
            self.counters.add(counter.name(), counter.value());
        }
    }

    /// Makes the report of the profiles added since the previous refresh, and the times of `history`; does
    /// nothing if no profile was added.
    pub(crate) fn refresh(&mut self, history: &FrameHistory) {
        if self.frames == 0 {
            return;
        }
        let report = &mut self.report;
        report.frames_per_second = history.frames_per_second();
        report.frame = history
            .stats(|sample| Some(sample.frame))
            .unwrap_or_default();
        report.cpu = history.stats(|sample| Some(sample.cpu)).unwrap_or_default();
        report.gpu = history.stats(|sample| sample.gpu);
        self.cpu_zones
            .drain_into(&mut self.all_cpu_zones, self.frames);
        report.overlay_cpu = find(&self.all_cpu_zones, OVERLAY).unwrap_or_default();
        report.cpu_zones.clear();
        report.cpu_zones.extend_from_slice(&self.all_cpu_zones);
        report
            .cpu_zones
            .sort_unstable_by(|a, b| b.per_frame.total_cmp(&a.per_frame));
        report.cpu_zones.truncate(TOP_ZONES);
        self.gpu_passes
            .drain_into(&mut report.gpu_passes, self.frames);
        report.overlay_gpu = find(&report.gpu_passes, OVERLAY);
        self.counters.drain_into(&mut report.counters, self.frames);
        report.counters.sort_unstable_by_key(|entry| entry.name);
        self.frames = 0;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fresnel_core::{profile_count, profile_scope};

    use super::*;
    use crate::profiling_overlay::history::FrameSample;
    use crate::profiling_overlay::test_profile::profile_of;

    /// Label of the thread recording the tests' zones.
    const THREAD: &str = "test.summary";

    /// A frame of the tests: `zones` nested zones and a count of `amount`.
    fn frame(zones: u32, amount: u64) -> FrameProfile {
        profile_of(THREAD, || {
            profile_scope!("test.outer");
            for _ in 0..zones {
                profile_scope!("test.inner");
            }
            profile_count!("test.count", amount);
        })
    }

    #[test]
    fn totals_are_averaged_per_frame_then_restart() {
        let mut totals = Totals::default();
        let mut entries = Vec::new();
        totals.add("a", 3);
        totals.add("b", 10);
        totals.add("a", 5);
        totals.drain_into(&mut entries, 2);
        assert_eq!(
            entries,
            [
                Entry {
                    name: "a",
                    per_frame: 4.0
                },
                Entry {
                    name: "b",
                    per_frame: 5.0
                },
            ]
        );
        totals.drain_into(&mut entries, 1);
        assert!(entries.iter().all(|entry| entry.per_frame == 0.0));
    }

    #[test]
    fn the_report_averages_the_frames_since_the_last_refresh() {
        let mut summary = Summary::default();
        let mut history = FrameHistory::new();
        for amount in [2, 4] {
            let profile = frame(3, amount);
            history.push(FrameSample::of(&profile, Duration::from_millis(10)));
            summary.add(&profile);
        }
        summary.refresh(&history);
        let report = summary.report();
        assert_eq!(find(&report.counters, "test.count"), Some(3.0));
        assert!((report.frames_per_second - 100.0).abs() < 1e-9);
        // Other tests' zones may be in the profile, and costlier: the test's are looked for among all of them.
        let outer = find(&summary.all_cpu_zones, "test.outer").expect("recorded");
        let inner = find(&summary.all_cpu_zones, "test.inner").expect("recorded");
        // A zone's time includes its children's.
        assert!(outer >= inner);
        // The costliest come first.
        let times: Vec<f64> = report
            .cpu_zones
            .iter()
            .map(|entry| entry.per_frame)
            .collect();
        assert!(times.windows(2).all(|pair| pair[0] >= pair[1]));
        assert!(report.cpu_zones.len() <= TOP_ZONES);
    }

    #[test]
    fn a_refresh_without_frames_keeps_the_report() {
        let mut summary = Summary::default();
        let mut history = FrameHistory::new();
        let profile = frame(1, 5);
        history.push(FrameSample::of(&profile, Duration::from_millis(10)));
        summary.add(&profile);
        summary.refresh(&history);
        summary.refresh(&history);
        assert_eq!(find(&summary.report().counters, "test.count"), Some(5.0));
    }
}
