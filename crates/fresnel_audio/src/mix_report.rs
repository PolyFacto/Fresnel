//! The mixer's counters, reported to the profiler once per frame (ADR 0015).

use crate::shared::MixTotals;

/// Thousandths in a whole.
const PER_MILLE: f64 = 1_000.0;
/// Nanoseconds in a second.
const NANOS_PER_SEC: f64 = 1e9;

/// The totals at the previous report, which each report counts from.
#[derive(Default)]
pub(crate) struct MixReport {
    previous: MixTotals,
}

impl MixReport {
    /// Reports what the mixer did since the previous report:
    ///
    /// - `audio.voices`: the voices playing;
    /// - `audio.mixer_load_permille`: the time spent mixing, in thousandths of the time the mix plays;
    /// - `audio.late_buffers`: buffers the device got late;
    /// - `audio.starved_frames`: frames of silence of streams behind their voice.
    pub(crate) fn publish(&mut self, totals: MixTotals) {
        let frames = totals.mixed_frames - self.previous.mixed_frames;
        let nanos = totals.mix_nanos - self.previous.mix_nanos;
        let plays_nanos = frames as f64 * NANOS_PER_SEC / f64::from(totals.output_rate.max(1));
        let load = if frames == 0 {
            0
        } else {
            (nanos as f64 * PER_MILLE / plays_nanos).round() as u64
        };
        fresnel_core::profile_set!("audio.voices", u64::from(totals.playing));
        fresnel_core::profile_set!("audio.mixer_load_permille", load);
        fresnel_core::profile_count!(
            "audio.late_buffers",
            totals.late_buffers - self.previous.late_buffers
        );
        fresnel_core::profile_count!(
            "audio.starved_frames",
            totals.starved_frames - self.previous.starved_frames
        );
        self.previous = totals;
    }
}
