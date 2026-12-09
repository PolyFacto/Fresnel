//! GPU timings of the render and compute passes, with the `profiling` feature (ADR 0029).
//!
//! The GPU writes a timestamp when each pass starts and ends. At the end of the frame they are sent back through
//! a [`Readback`] ring; a later frame reads them, and reports the passes to the profiler. Nothing ever waits for
//! the GPU: the timings arrive a few frames late, and a frame that finds every readback buffer still on its way
//! is not timed.

use std::time::Duration;

use fresnel_core::log::Level;
use fresnel_core::profile::{GpuZone, record_gpu_zones};
use fresnel_core::{info, log_every, profile_set};
use wgpu::{
    Adapter, Buffer, BufferAddress, BufferDescriptor, BufferUsages, CommandEncoder,
    ComputePassTimestampWrites, Device, Features, QUERY_SIZE, QuerySet, QuerySetDescriptor,
    QueryType, Queue, RenderPassTimestampWrites,
};

use crate::readback::{READBACK_SLOTS, Readback};

/// The counter of the GPU time of the latest measured frame, in nanoseconds.
pub(crate) const GPU_FRAME_COUNTER: &str = "render.gpu_frame_ns";

/// Passes of a frame that can be timed; later passes of the frame are not.
const MAX_TIMED_PASSES: usize = 16;
/// Timestamps of a pass: its start and its end.
const TIMESTAMPS_PER_PASS: usize = 2;
/// Bytes of a timestamp.
const TIMESTAMP_SIZE: usize = QUERY_SIZE as usize;
/// Timestamps of a frame, at most.
const MAX_TIMESTAMPS: u32 = (MAX_TIMED_PASSES * TIMESTAMPS_PER_PASS) as u32;
/// Bytes of a frame's timestamps, at most.
const MAX_TIMESTAMPS_SIZE: BufferAddress =
    MAX_TIMESTAMPS as BufferAddress * QUERY_SIZE as BufferAddress;
/// Interval between two warnings that a frame has more passes than can be timed, which may repeat every frame.
const TOO_MANY_PASSES_REPORT_INTERVAL: Duration = Duration::from_secs(1);

/// The optional GPU features GPU timings need, among those `adapter` offers.
pub(crate) fn required_features(adapter: &Adapter) -> Features {
    adapter.features() & Features::TIMESTAMP_QUERY
}

/// Times the render and compute passes on the GPU and reports them to the profiler.
pub(crate) struct GpuTimer {
    /// `None` when the GPU writes no timestamps.
    timestamps: Option<Timestamps>,
}

impl GpuTimer {
    /// A timer for the passes of `device`, which the device opened with [`required_features`]. Logs once that
    /// GPU timings are unavailable when the GPU does not support timestamps.
    pub(crate) fn new(device: &Device, queue: &Queue) -> Self {
        let nanos_per_tick = f64::from(queue.get_timestamp_period());
        let is_supported =
            device.features().contains(Features::TIMESTAMP_QUERY) && nanos_per_tick > 0.0;
        if !is_supported {
            info!("GPU timings unavailable: the GPU does not support timestamp queries");
        }
        Self {
            timestamps: is_supported.then(|| Timestamps::new(device, nanos_per_tick)),
        }
    }

    /// Reads the timings the GPU has returned since the previous frame, without waiting (the device must have
    /// been polled), and reports the latest measured frame to the profiler (again if no newer one has arrived):
    /// its passes as GPU zones, and the time from the start of its first pass to the end of its last as the
    /// `render.gpu_frame_ns` counter.
    pub(crate) fn read_back(&mut self) {
        if let Some(timestamps) = &mut self.timestamps {
            timestamps.read_back();
        }
    }

    /// The timestamps to write around the next render pass of the frame, named `name`; `None` if the frame is not
    /// timed (no timestamps, every readback buffer on its way, or more than [`MAX_TIMED_PASSES`] passes).
    pub(crate) fn pass(&mut self, name: &'static str) -> Option<RenderPassTimestampWrites<'_>> {
        self.span_pass(name, 0, 1)
    }

    /// The timestamps to write around render pass `index` of `count` consecutive passes of the frame timed
    /// together as one GPU zone named `name`: the first's start, the last's end, nothing around the others. Asked
    /// for each pass in turn, from index 0; the zone is not timed if the frame is not (see [`pass`](Self::pass)).
    pub(crate) fn span_pass(
        &mut self,
        name: &'static str,
        index: usize,
        count: usize,
    ) -> Option<RenderPassTimestampWrites<'_>> {
        let timestamps = self.timestamps.as_mut()?;
        let is_first = index == 0;
        if is_first {
            timestamps.span_start = timestamps.next_pass(name).map(|(_, start)| start);
        }
        let start = timestamps.span_start?;
        let is_last = index + 1 == count;
        (is_first || is_last).then_some(RenderPassTimestampWrites {
            query_set: &timestamps.queries,
            beginning_of_pass_write_index: is_first.then_some(start),
            end_of_pass_write_index: is_last.then_some(start + 1),
        })
    }

    /// What [`pass`](Self::pass) gives for a compute pass.
    pub(crate) fn compute_pass(
        &mut self,
        name: &'static str,
    ) -> Option<ComputePassTimestampWrites<'_>> {
        let (query_set, start) = self.timestamps.as_mut()?.next_pass(name)?;
        Some(ComputePassTimestampWrites {
            query_set,
            beginning_of_pass_write_index: Some(start),
            end_of_pass_write_index: Some(start + 1),
        })
    }

    /// Records into `encoder`, after the frame's last pass, the copy of its timestamps to the GPU's readback
    /// buffer, mapped once the GPU has finished the frame.
    pub(crate) fn resolve(&mut self, encoder: &mut CommandEncoder) {
        if let Some(timestamps) = &mut self.timestamps {
            timestamps.resolve(encoder);
        }
    }
}

/// The GPU's timestamps and the buffers they come back through.
struct Timestamps {
    queries: QuerySet,
    /// Where the timestamps are written for the GPU's copy to a readback buffer.
    resolved: Buffer,
    readback: Readback,
    /// Names of the timed passes of each readback slot's frame, in the order they run.
    passes: [Vec<&'static str>; READBACK_SLOTS],
    /// Nanoseconds per timestamp tick.
    nanos_per_tick: f64,
    /// The passes of the latest measured frame, and its time from the first start to the last end.
    latest: Vec<GpuZone>,
    latest_frame_nanos: u64,
    /// The first of the two timestamps of the passes timed together under way ([`GpuTimer::span_pass`]); `None`
    /// if they are not timed.
    span_start: Option<u32>,
}

impl Timestamps {
    fn new(device: &Device, nanos_per_tick: f64) -> Self {
        Self {
            queries: device.create_query_set(&QuerySetDescriptor {
                label: Some("render.gpu_timer"),
                ty: QueryType::Timestamp,
                count: MAX_TIMESTAMPS,
            }),
            resolved: device.create_buffer(&BufferDescriptor {
                label: Some("render.gpu_timer"),
                size: MAX_TIMESTAMPS_SIZE,
                usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            readback: Readback::new(device, "render.gpu_timer", MAX_TIMESTAMPS_SIZE),
            passes: std::array::from_fn(|_| Vec::with_capacity(MAX_TIMED_PASSES)),
            nanos_per_tick,
            latest: Vec::with_capacity(MAX_TIMED_PASSES),
            latest_frame_nanos: 0,
            span_start: None,
        }
    }

    fn read_back(&mut self) {
        // From the oldest frame to the newest, so that the newest measured is the one kept.
        let (passes, latest, nanos_per_tick) =
            (&mut self.passes, &mut self.latest, self.nanos_per_tick);
        let mut frame_nanos = None;
        self.readback.receive(|slot, bytes| {
            if let Some(bytes) = bytes {
                let size = passes[slot].len() * TIMESTAMPS_PER_PASS * TIMESTAMP_SIZE;
                frame_nanos = Some(passes_from_timestamps(
                    &passes[slot],
                    &bytes[..size],
                    nanos_per_tick,
                    latest,
                ));
            }
            passes[slot].clear();
        });
        if let Some(frame_nanos) = frame_nanos {
            self.latest_frame_nanos = frame_nanos;
        }
        if !self.latest.is_empty() {
            record_gpu_zones(&self.latest);
            profile_set!(GPU_FRAME_COUNTER, self.latest_frame_nanos);
        }
    }

    /// The query set and the index of the first of the two timestamps of the next pass, named `name`.
    fn next_pass(&mut self, name: &'static str) -> Option<(&QuerySet, u32)> {
        let passes = &mut self.passes[self.readback.free_slot()?];
        if passes.len() == MAX_TIMED_PASSES {
            log_every!(
                TOO_MANY_PASSES_REPORT_INTERVAL,
                Level::Warn,
                "the frame has more than {MAX_TIMED_PASSES} passes: {name} and the next ones are not timed"
            );
            return None;
        }
        let start = (passes.len() * TIMESTAMPS_PER_PASS) as u32;
        passes.push(name);
        Some((&self.queries, start))
    }

    fn resolve(&mut self, encoder: &mut CommandEncoder) {
        let Some(slot) = self.readback.free_slot() else {
            return;
        };
        let passes = self.passes[slot].len();
        if passes == 0 {
            return;
        }
        let timestamps = (passes * TIMESTAMPS_PER_PASS) as u32;
        let size = BufferAddress::from(timestamps) * BufferAddress::from(QUERY_SIZE);
        encoder.resolve_query_set(&self.queries, 0..timestamps, &self.resolved, 0);
        self.readback.send(encoder, &self.resolved, size);
    }
}

/// Replaces `zones` with the `passes` timed by `timestamps` (the start then the end of each pass, in ticks of
/// `nanos_per_tick` nanoseconds); returns the time from the start of the first pass to the end of the last.
///
/// Times that run backwards (a GPU clock that wrapped around, a driver's glitch) count as zero.
fn passes_from_timestamps(
    passes: &[&'static str],
    timestamps: &[u8],
    nanos_per_tick: f64,
    zones: &mut Vec<GpuZone>,
) -> u64 {
    zones.clear();
    let nanos = |ticks: u64| (ticks as f64 * nanos_per_tick) as u64;
    let (pass_timestamps, _) = timestamps.as_chunks::<{ TIMESTAMP_SIZE * TIMESTAMPS_PER_PASS }>();
    let pass_ticks = pass_timestamps.iter().map(|pass| {
        let (start, end) = pass.split_at(TIMESTAMP_SIZE);
        (
            bytemuck::pod_read_unaligned::<u64>(start),
            bytemuck::pod_read_unaligned::<u64>(end),
        )
    });
    let mut first_start = None;
    let mut last_end = 0;
    for (&name, (start, end)) in passes.iter().zip(pass_ticks) {
        let first_start = *first_start.get_or_insert(start);
        zones.push(GpuZone::new(
            name,
            nanos(start.saturating_sub(first_start)),
            nanos(end.saturating_sub(start)),
        ));
        last_end = last_end.max(end);
    }
    first_start.map_or(0, |first_start| nanos(last_end.saturating_sub(first_start)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two nanoseconds per tick.
    const NANOS_PER_TICK: f64 = 2.0;

    fn bytes(timestamps: &[u64]) -> Vec<u8> {
        bytemuck::cast_slice(timestamps).to_vec()
    }

    #[test]
    fn passes_start_from_the_first_and_last_their_own_time() {
        let mut zones = Vec::new();
        let frame_nanos = passes_from_timestamps(
            &["render.a", "render.b"],
            &bytes(&[1_000, 1_150, 1_200, 1_250]),
            NANOS_PER_TICK,
            &mut zones,
        );
        assert_eq!(
            zones,
            [
                GpuZone::new("render.a", 0, 300),
                GpuZone::new("render.b", 400, 100),
            ]
        );
        assert_eq!(frame_nanos, 500);
    }

    #[test]
    fn the_frame_ends_with_the_latest_end() {
        let mut zones = Vec::new();
        // The GPU may overlap passes: the second ends before the first.
        let frame_nanos = passes_from_timestamps(
            &["render.a", "render.b"],
            &bytes(&[0, 100, 10, 50]),
            NANOS_PER_TICK,
            &mut zones,
        );
        assert_eq!(frame_nanos, 200);
    }

    #[test]
    fn backward_times_count_as_zero() {
        let mut zones = Vec::new();
        let frame_nanos = passes_from_timestamps(
            &["render.a"],
            &bytes(&[500, 400]),
            NANOS_PER_TICK,
            &mut zones,
        );
        assert_eq!(zones, [GpuZone::new("render.a", 0, 0)]);
        assert_eq!(frame_nanos, 0);
    }

    #[test]
    fn previous_zones_are_replaced() {
        let mut zones = vec![GpuZone::new("render.old", 0, 1)];
        passes_from_timestamps(&["render.a"], &bytes(&[0, 1]), NANOS_PER_TICK, &mut zones);
        assert_eq!(zones, [GpuZone::new("render.a", 0, 2)]);
    }
}
