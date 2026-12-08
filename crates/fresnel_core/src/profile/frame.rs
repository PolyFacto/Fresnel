//! Per-frame collection of zones and counters.

use super::counter::{self, CounterSample};
use super::gpu::{self, GpuZone};
use super::thread;
use super::ticks::TickScale;
use super::zone::{RawZone, ZoneRecord};

/// Everything measured during one frame: the zones of every thread, the counters, and the latest GPU timings.
///
/// Create one and pass it to [`collect_frame`] every frame: its buffers are reused, so collection stops
/// allocating once they have grown to a frame's needs.
#[derive(Debug, Default)]
pub struct FrameProfile {
    threads: Vec<ThreadProfile>,
    counters: Vec<CounterSample>,
    gpu_zones: Vec<GpuZone>,
}

impl FrameProfile {
    /// An empty profile, to be filled by [`collect_frame`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// One entry per thread that has recorded zones since the program started (and was still running at the
    /// previous collection), in the order the threads first recorded a zone.
    #[must_use]
    pub fn threads(&self) -> &[ThreadProfile] {
        &self.threads
    }

    /// Every counter used since the program started, sorted by name.
    #[must_use]
    pub fn counters(&self) -> &[CounterSample] {
        &self.counters
    }

    /// Value of the counter `name` over the frame, if it has ever been used.
    #[must_use]
    pub fn counter(&self, name: &str) -> Option<u64> {
        self.counters
            .binary_search_by(|sample| sample.name().cmp(name))
            .ok()
            .map(|index| self.counters[index].value())
    }

    /// Total time of the zones named `name` over the frame, on every thread, in nanoseconds; 0 if none ran.
    ///
    /// A zone nested in another of the same name counts twice.
    #[must_use]
    pub fn zone_nanos(&self, name: &str) -> u64 {
        self.threads
            .iter()
            .map(|thread| thread.zone_nanos(name))
            .sum()
    }

    /// The render passes of the latest frame the GPU has measured, in the order they ran: a frame drawn a few
    /// frames before this one, since the GPU returns its timings late. Empty when the renderer reported none
    /// (no GPU timings on this GPU, nothing drawn).
    #[must_use]
    pub fn gpu_zones(&self) -> &[GpuZone] {
        &self.gpu_zones
    }
}

/// Zones one thread completed during a frame.
#[derive(Debug, Default)]
pub struct ThreadProfile {
    pub(crate) label: String,
    zones: Vec<ZoneRecord>,
    /// Zones taken from the thread, before conversion; kept to be swapped with the thread's buffer.
    pub(crate) raw_zones: Vec<RawZone>,
}

impl ThreadProfile {
    /// The thread's name, or its id when it has none.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Zones in the order they started: each zone is followed by its children (depth + 1), so the list reads
    /// as a tree. A zone still open at collection time is reported by the frame in which it ends.
    #[must_use]
    pub fn zones(&self) -> &[ZoneRecord] {
        &self.zones
    }

    /// Total time of the thread's zones named `name`, in nanoseconds; 0 if none ran.
    ///
    /// A zone nested in another of the same name counts twice.
    #[must_use]
    pub fn zone_nanos(&self, name: &str) -> u64 {
        self.zones
            .iter()
            .filter(|zone| zone.name() == name)
            .map(ZoneRecord::duration_nanos)
            .sum()
    }
}

/// Moves the zones, counters and GPU zones recorded since the previous call into `frame`, replacing its
/// contents.
///
/// Called once per frame by the main loop. Counters restart from zero.
pub fn collect_frame(frame: &mut FrameProfile) {
    thread::drain_zones(&mut frame.threads);
    let scale = TickScale::measure();
    for profile in &mut frame.threads {
        // Zones are recorded when they end, children before their parent.
        profile.raw_zones.sort_unstable_by_key(RawZone::begin_order);
        profile.zones.clear();
        profile
            .zones
            .extend(profile.raw_zones.iter().map(|raw| raw.to_record(&scale)));
    }
    counter::drain_counters(&mut frame.counters);
    gpu::drain_gpu_zones(&mut frame.gpu_zones);
}
