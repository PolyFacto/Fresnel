//! GPU timings: how long the GPU spent in each render pass, reported by the renderer.
//!
//! The GPU measures its passes with its own clock and returns the results a few frames later. The renderer
//! reports the latest measurements it has with [`record_gpu_zones`] once per frame; the next
//! [`collect_frame`](super::collect_frame) moves them into the frame profile.

use std::mem;
use std::sync::Mutex;

use super::lock;

/// GPU zones recorded since the previous collection.
static RECORDED: Mutex<Vec<GpuZone>> = Mutex::new(Vec::new());

/// The time the GPU spent in one render pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuZone {
    name: &'static str,
    start_nanos: u64,
    duration_nanos: u64,
}

impl GpuZone {
    /// The pass `name` (by convention `area.what`, e.g. `"render.main"`), which started `start_nanos` after the
    /// first pass of its frame started on the GPU, and lasted `duration_nanos`.
    #[must_use]
    pub const fn new(name: &'static str, start_nanos: u64, duration_nanos: u64) -> Self {
        Self {
            name,
            start_nanos,
            duration_nanos,
        }
    }

    /// Name of the pass.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Start time, in nanoseconds since the first pass of the same frame started on the GPU. The GPU's clock
    /// is not the CPU's: GPU and CPU times cannot be compared.
    #[must_use]
    pub const fn start_nanos(&self) -> u64 {
        self.start_nanos
    }

    /// Time the GPU spent in the pass, in nanoseconds.
    #[must_use]
    pub const fn duration_nanos(&self) -> u64 {
        self.duration_nanos
    }
}

/// Reports `zones`, the passes of the latest frame the GPU has measured, in the order they ran, for the next
/// collection. Replaces what was reported since the previous collection.
///
/// Called by the renderer once per frame, with the same zones again when no newer measurement has arrived.
pub fn record_gpu_zones(zones: &[GpuZone]) {
    let mut recorded = lock(&RECORDED);
    recorded.clear();
    recorded.extend_from_slice(zones);
}

/// Replaces `zones` with the zones recorded since the previous collection, and clears them.
///
/// Buffers are swapped, not copied: neither side allocates once warmed up.
pub(crate) fn drain_gpu_zones(zones: &mut Vec<GpuZone>) {
    zones.clear();
    mem::swap(zones, &mut *lock(&RECORDED));
}
