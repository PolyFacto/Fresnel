//! GPU timings of the render passes, with the `profiling` feature (ADR 0029).
//!
//! The GPU writes a timestamp when each pass starts and ends. At the end of the frame they are copied into a
//! readback buffer, which the GPU maps once it has finished the frame; a later frame reads it, and reports the
//! passes to the profiler. Nothing ever waits for the GPU: the timings arrive a few frames late, and a frame
//! that finds every readback buffer still on its way is not timed.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use fresnel_core::log::Level;
use fresnel_core::profile::{GpuZone, record_gpu_zones};
use fresnel_core::{debug, info, log_every, profile_set};
use wgpu::{
    Adapter, Buffer, BufferAddress, BufferDescriptor, BufferUsages, CommandEncoder, Device,
    Features, MapMode, PollType, QUERY_SIZE, QuerySet, QuerySetDescriptor, QueryType, Queue,
    RenderPassTimestampWrites,
};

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
/// Frames whose timings can be on their way back at once. The GPU runs up to two frames behind the CPU (frames
/// in flight), and a buffer is mapped at the first poll after the GPU finishes its frame: four leave a margin.
const READBACK_SLOTS: usize = 4;
/// Interval between two warnings that a frame has more passes than can be timed, which may repeat every frame.
const TOO_MANY_PASSES_REPORT_INTERVAL: Duration = Duration::from_secs(1);

/// Where a readback buffer stands, in [`ReadbackSlot::state`].
const FREE: u8 = 0;
/// Its frame was submitted; the GPU maps the buffer once the frame is done.
const IN_FLIGHT: u8 = 1;
/// Mapped: its timestamps can be read.
const READY: u8 = 2;
/// The mapping failed (GPU lost): its timestamps are lost.
const FAILED: u8 = 3;

/// The optional GPU features GPU timings need, among those `adapter` offers.
pub(crate) fn required_features(adapter: &Adapter) -> Features {
    adapter.features() & Features::TIMESTAMP_QUERY
}

/// Times the render passes on the GPU and reports them to the profiler.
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

    /// Reads the timings the GPU has returned since the previous frame, without waiting, and reports the latest
    /// measured frame to the profiler (again if no newer one has arrived): its passes as GPU zones, and the
    /// time from the start of its first pass to the end of its last as the `render.gpu_frame_ns` counter.
    pub(crate) fn read_back(&mut self, device: &Device) {
        if let Some(timestamps) = &mut self.timestamps {
            timestamps.read_back(device);
        }
    }

    /// The timestamps to write around the next pass of the frame, named `name`; `None` if the frame is not
    /// timed (no timestamps, every readback buffer on its way, or more than [`MAX_TIMED_PASSES`] passes).
    pub(crate) fn pass(&mut self, name: &'static str) -> Option<RenderPassTimestampWrites<'_>> {
        self.timestamps.as_mut()?.pass(name)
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
    /// Ring of readback buffers, used in turn: the one of the frame being recorded is `slots[next]`.
    slots: [ReadbackSlot; READBACK_SLOTS],
    next: usize,
    /// Nanoseconds per timestamp tick.
    nanos_per_tick: f64,
    /// The passes of the latest measured frame, and its time from the first start to the last end.
    latest: Vec<GpuZone>,
    latest_frame_nanos: u64,
}

impl Timestamps {
    fn new(device: &Device, nanos_per_tick: f64) -> Self {
        Self {
            queries: device.create_query_set(&QuerySetDescriptor {
                label: Some("render.gpu_timer"),
                ty: QueryType::Timestamp,
                count: MAX_TIMESTAMPS,
            }),
            resolved: create_buffer(device, BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC),
            slots: std::array::from_fn(|_| ReadbackSlot::new(device)),
            next: 0,
            nanos_per_tick,
            latest: Vec::with_capacity(MAX_TIMED_PASSES),
            latest_frame_nanos: 0,
        }
    }

    fn read_back(&mut self, device: &Device) {
        // Fires the callbacks of the mappings the GPU has completed.
        if let Err(error) = device.poll(PollType::Poll) {
            debug!("GPU timings: polling the device failed: {error}");
        }
        // From the oldest frame to the newest, so that the newest measured is the one kept.
        for offset in 0..READBACK_SLOTS {
            let slot = &mut self.slots[(self.next + offset) % READBACK_SLOTS];
            match slot.state.load(Ordering::Acquire) {
                READY => {
                    if let Some(frame_nanos) = slot.read(self.nanos_per_tick, &mut self.latest) {
                        self.latest_frame_nanos = frame_nanos;
                    }
                }
                FAILED => slot.free(),
                _ => {}
            }
        }
        if !self.latest.is_empty() {
            record_gpu_zones(&self.latest);
            profile_set!(GPU_FRAME_COUNTER, self.latest_frame_nanos);
        }
    }

    fn pass(&mut self, name: &'static str) -> Option<RenderPassTimestampWrites<'_>> {
        let slot = &mut self.slots[self.next];
        if slot.state.load(Ordering::Acquire) != FREE {
            return None;
        }
        if slot.passes.len() == MAX_TIMED_PASSES {
            log_every!(
                TOO_MANY_PASSES_REPORT_INTERVAL,
                Level::Warn,
                "the frame has more than {MAX_TIMED_PASSES} render passes: {name} and the next ones are not timed"
            );
            return None;
        }
        let start = (slot.passes.len() * TIMESTAMPS_PER_PASS) as u32;
        slot.passes.push(name);
        Some(RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(start),
            end_of_pass_write_index: Some(start + 1),
        })
    }

    fn resolve(&mut self, encoder: &mut CommandEncoder) {
        let slot = &self.slots[self.next];
        if slot.passes.is_empty() || slot.state.load(Ordering::Acquire) != FREE {
            return;
        }
        let timestamps = (slot.passes.len() * TIMESTAMPS_PER_PASS) as u32;
        let size = BufferAddress::from(timestamps) * BufferAddress::from(QUERY_SIZE);
        encoder.resolve_query_set(&self.queries, 0..timestamps, &self.resolved, 0);
        encoder.copy_buffer_to_buffer(&self.resolved, 0, &slot.buffer, 0, size);
        slot.state.store(IN_FLIGHT, Ordering::Release);
        let state = Arc::clone(&slot.state);
        encoder.map_buffer_on_submit(&slot.buffer, MapMode::Read, ..size, move |result| {
            let new_state = if result.is_ok() { READY } else { FAILED };
            state.store(new_state, Ordering::Release);
        });
        self.next = (self.next + 1) % READBACK_SLOTS;
    }
}

/// A buffer the timestamps of a frame come back through, and the passes they time.
struct ReadbackSlot {
    buffer: Buffer,
    /// Names of the frame's timed passes, in the order they run.
    passes: Vec<&'static str>,
    /// [`FREE`], [`IN_FLIGHT`], [`READY`] or [`FAILED`]; set to the last two by the GPU's mapping callback.
    state: Arc<AtomicU8>,
}

impl ReadbackSlot {
    fn new(device: &Device) -> Self {
        Self {
            buffer: create_buffer(device, BufferUsages::MAP_READ | BufferUsages::COPY_DST),
            passes: Vec::with_capacity(MAX_TIMED_PASSES),
            state: Arc::new(AtomicU8::new(FREE)),
        }
    }

    /// Reads the mapped timestamps into `zones`, then frees the slot; returns the frame's time from the start of
    /// its first pass to the end of its last, or `None` (and `zones` untouched) if the buffer cannot be read.
    fn read(&mut self, nanos_per_tick: f64, zones: &mut Vec<GpuZone>) -> Option<u64> {
        let size = (self.passes.len() * TIMESTAMPS_PER_PASS * TIMESTAMP_SIZE) as BufferAddress;
        let frame_nanos = match self.buffer.get_mapped_range(..size) {
            Ok(bytes) => Some(passes_from_timestamps(
                &self.passes,
                &bytes,
                nanos_per_tick,
                zones,
            )),
            Err(error) => {
                debug!("GPU timings: cannot read the timestamps: {error}");
                None
            }
        };
        self.buffer.unmap();
        self.free();
        frame_nanos
    }

    fn free(&mut self) {
        self.passes.clear();
        self.state.store(FREE, Ordering::Release);
    }
}

/// A buffer of `usage` holding a frame's timestamps.
fn create_buffer(device: &Device, usage: BufferUsages) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some("render.gpu_timer"),
        size: MAX_TIMESTAMPS_SIZE,
        usage,
        mapped_at_creation: false,
    })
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
