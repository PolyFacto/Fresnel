//! What the audio thread tells the game without a queue: which voices ended, and what mixing costs.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Written by the audio thread (and the output), read by the game once per frame.
pub(crate) struct Shared {
    /// By voice slot: the generation of the latest voice that ended in it.
    finished: Box<[AtomicU32]>,
    /// Frames mixed since the start.
    mixed_frames: AtomicU64,
    /// Time spent mixing and writing the output since the start, in nanoseconds.
    mix_nanos: AtomicU64,
    /// Buffers the output got late: mixed slower than they play, or reported lost by the device.
    late_buffers: AtomicU64,
    /// Frames of silence caused by streams behind their voice.
    starved_frames: AtomicU64,
    /// Voices playing at the end of the latest chunk.
    playing: AtomicU32,
    /// The output's frames per second.
    output_rate: AtomicU32,
}

/// The counters of [`Shared`] at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MixTotals {
    pub(crate) mixed_frames: u64,
    pub(crate) mix_nanos: u64,
    pub(crate) late_buffers: u64,
    pub(crate) starved_frames: u64,
    pub(crate) playing: u32,
    pub(crate) output_rate: u32,
}

impl Shared {
    /// Nothing ended in any of `slots` voice slots, and nothing was mixed, at `output_rate` frames per second.
    pub(crate) fn new(slots: usize, output_rate: u32) -> Self {
        Self {
            finished: (0..slots).map(|_| AtomicU32::new(0)).collect(),
            mixed_frames: AtomicU64::new(0),
            mix_nanos: AtomicU64::new(0),
            late_buffers: AtomicU64::new(0),
            starved_frames: AtomicU64::new(0),
            playing: AtomicU32::new(0),
            output_rate: AtomicU32::new(output_rate),
        }
    }

    /// The voice of `generation` in `slot` ended. Its source was dropped before: once the game sees this, the
    /// memory it kept for it can go.
    pub(crate) fn finish(&self, slot: usize, generation: u32) {
        self.finished[slot].store(generation, Ordering::Release);
    }

    /// The generation of the latest voice that ended in `slot`.
    pub(crate) fn finished(&self, slot: usize) -> u32 {
        self.finished[slot].load(Ordering::Acquire)
    }

    /// A chunk of `frames` frames was mixed, `playing` voices playing on after it and `starved_frames` frames
    /// of streams missing.
    pub(crate) fn record_chunk(&self, frames: usize, playing: u32, starved_frames: u32) {
        self.mixed_frames
            .fetch_add(frames as u64, Ordering::Relaxed);
        self.starved_frames
            .fetch_add(u64::from(starved_frames), Ordering::Relaxed);
        self.playing.store(playing, Ordering::Relaxed);
    }

    /// Mixing and writing a buffer of the output took `nanos` nanoseconds; `is_late` if longer than it plays.
    pub(crate) fn record_buffer(&self, nanos: u64, is_late: bool) {
        self.mix_nanos.fetch_add(nanos, Ordering::Relaxed);
        if is_late {
            self.record_late_buffer();
        }
    }

    /// The device reported a buffer it played late, or never got.
    pub(crate) fn record_late_buffer(&self) {
        self.late_buffers.fetch_add(1, Ordering::Relaxed);
    }

    /// The output now plays `output_rate` frames per second.
    pub(crate) fn set_output_rate(&self, output_rate: u32) {
        self.output_rate.store(output_rate, Ordering::Relaxed);
    }

    /// The counters now.
    pub(crate) fn totals(&self) -> MixTotals {
        MixTotals {
            mixed_frames: self.mixed_frames.load(Ordering::Relaxed),
            mix_nanos: self.mix_nanos.load(Ordering::Relaxed),
            late_buffers: self.late_buffers.load(Ordering::Relaxed),
            starved_frames: self.starved_frames.load(Ordering::Relaxed),
            playing: self.playing.load(Ordering::Relaxed),
            output_rate: self.output_rate.load(Ordering::Relaxed),
        }
    }
}
