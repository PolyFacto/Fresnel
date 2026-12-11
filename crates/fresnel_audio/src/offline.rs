//! The mix without a device: rendered on demand, for tests, tools and benchmarks.

use crate::mixer::{CHUNK_FRAMES, Mixer};
use crate::streaming::Streamer;

/// The output of an [`Audio`](crate::Audio) made by
/// [`with_offline_output`](crate::Audio::with_offline_output): its frames are mixed when asked for, as fast as
/// the machine goes, and its streams decoded when asked to.
pub struct OfflineOutput {
    mixer: Mixer,
    streamer: Streamer,
}

impl OfflineOutput {
    pub(crate) fn new(mixer: Mixer, streamer: Streamer) -> Self {
        Self { mixer, streamer }
    }

    /// Fills `out` with the next frames of the mix, left then right, after applying what the game asked since
    /// the previous call. Never allocates.
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        for chunk in out.chunks_mut(CHUNK_FRAMES) {
            chunk.copy_from_slice(self.mixer.render(chunk.len()));
        }
    }

    /// Decodes the streamed sounds playing ahead of their voices, as the device thread does every 10 ms.
    pub fn decode_streams(&mut self) {
        self.streamer.refill();
    }

    /// The output's frames per second.
    #[must_use]
    pub fn output_rate(&self) -> u32 {
        self.mixer.output_rate()
    }
}
