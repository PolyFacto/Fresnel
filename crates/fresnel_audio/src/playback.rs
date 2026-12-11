//! A sound playing on the audio thread: read at its pitch and the output's sample rate, at its volume.

use crate::interpolation::hermite;
use crate::mixer::seconds_to_frames;
use crate::ramp::Ramp;
use crate::sound::Frame;
use crate::source::{Pull, Source};

/// Frames read past the end of a sound before its voice ends: the interpolation window then holds only
/// silence, so the sound's last frame was heard whole.
const END_PADDING_FRAMES: u8 = 3;
/// Frames a voice reads before its first output: the interpolation window, but its first frame, which is the
/// silence before the sound.
const START_FRAMES: usize = 3;
/// A frame of silence.
const SILENCE: Frame = [0.0; 2];

/// How a voice starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct VoiceStart {
    /// The bus it plays on.
    pub(crate) bus: usize,
    /// Its volume, as an amplitude.
    pub(crate) volume: f32,
    /// Its pitch: 2 plays it an octave higher, and twice as fast.
    pub(crate) pitch: f32,
    /// Where it stands between the ears, from -1 (left) to 1 (right).
    pub(crate) pan: f32,
    /// Seconds its volume rises over from silence; zero starts it at its volume.
    pub(crate) fade_in_secs: f32,
}

/// What rendering a voice did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rendered {
    /// Whether the voice plays on; `false` once its sound is over, or its fade out is.
    pub(crate) is_playing: bool,
    /// Frames of silence a stream behind its voice caused.
    pub(crate) starved_frames: u32,
}

/// A sound being played, on the audio thread.
pub(crate) struct Playback {
    source: Source,
    /// The frames around the read position: the one before, the two it lies between, the one after.
    window: [Frame; 4],
    /// Where the voice reads, from 0 to 1, between `window[1]` and `window[2]`.
    position: f32,
    /// The sound's frames per output frame at pitch 1.
    rate_ratio: f32,
    pitch: Ramp,
    gain: Ramp,
    /// From -1 (left) to 1 (right).
    pan: Ramp,
    bus: usize,
    /// Whether its window was filled: a stream may make the voice wait for its first frames.
    is_started: bool,
    /// Whether it ends once its volume reaches zero.
    is_stopping: bool,
    /// Silent frames read into the window past the end of the sound.
    frames_past_end: u8,
}

impl Playback {
    /// `source`, about to play as `start` says, at `output_rate` frames per second.
    pub(crate) fn new(source: Source, start: &VoiceStart, output_rate: u32) -> Self {
        let mut gain = Ramp::new(0.0);
        gain.set(
            start.volume,
            seconds_to_frames(start.fade_in_secs, output_rate),
        );
        let rate_ratio = source.sample_rate() as f32 / output_rate as f32;
        Self {
            source,
            window: [SILENCE; 4],
            position: 0.0,
            rate_ratio,
            pitch: Ramp::new(start.pitch),
            gain,
            pan: Ramp::new(start.pan),
            bus: start.bus,
            is_started: false,
            is_stopping: false,
            frames_past_end: 0,
        }
    }

    /// The bus it plays on.
    pub(crate) fn bus(&self) -> usize {
        self.bus
    }

    pub(crate) fn set_bus(&mut self, bus: usize) {
        self.bus = bus;
    }

    /// Moves its volume to `volume` over `frames` frames.
    pub(crate) fn set_volume(&mut self, volume: f32, frames: u32) {
        if !self.is_stopping {
            self.gain.set(volume, frames);
        }
    }

    /// Moves its pitch to `pitch` over `frames` frames.
    pub(crate) fn set_pitch(&mut self, pitch: f32, frames: u32) {
        self.pitch.set(pitch, frames);
    }

    /// Moves it between the ears to `pan`, from -1 (left) to 1 (right), over `frames` frames.
    pub(crate) fn set_pan(&mut self, pan: f32, frames: u32) {
        self.pan.set(pan, frames);
    }

    /// Fades it out over `frames` frames, then ends it.
    pub(crate) fn stop(&mut self, frames: u32) {
        self.gain.set(0.0, frames);
        self.is_stopping = true;
    }

    /// The output now plays `output_rate` frames per second.
    pub(crate) fn set_output_rate(&mut self, output_rate: u32) {
        self.rate_ratio = self.source.sample_rate() as f32 / output_rate as f32;
    }

    /// Adds the voice's next frames to `out`, one per frame of `out`.
    pub(crate) fn render(&mut self, out: &mut [Frame]) -> Rendered {
        let mut rendered = Rendered {
            is_playing: true,
            starved_frames: 0,
        };
        if !self.is_started {
            if !self.source.has_frames(START_FRAMES) {
                return rendered;
            }
            for _ in 0..START_FRAMES {
                self.read_next();
            }
            self.is_started = true;
        }
        'frames: for frame in out {
            while self.position >= 1.0 {
                if !self.read_next() {
                    // The stream is behind: silence, until it catches up.
                    rendered.starved_frames += 1;
                    continue 'frames;
                }
                self.position -= 1.0;
            }
            if self.frames_past_end >= END_PADDING_FRAMES {
                rendered.is_playing = false;
                return rendered;
            }
            let sample = hermite(&self.window, self.position);
            let gain = self.gain.next();
            let [left, right] = balance(self.pan.next());
            frame[0] += sample[0] * gain * left;
            frame[1] += sample[1] * gain * right;
            self.position += self.pitch.next() * self.rate_ratio;
            if self.is_stopping && self.gain.is_settled() {
                rendered.is_playing = false;
                return rendered;
            }
        }
        rendered
    }

    /// Slides the window by one frame, reading the next from the source; `false` if a stream has none yet.
    fn read_next(&mut self) -> bool {
        let next = match self.source.pull() {
            Pull::Frame(frame) => frame,
            Pull::Ended => {
                self.frames_past_end = self.frames_past_end.saturating_add(1);
                SILENCE
            }
            Pull::Starved => return false,
        };
        self.window.rotate_left(1);
        self.window[3] = next;
        true
    }
}

/// The gains of the left and right ears for `pan`, from -1 (left) to 1 (right): the ear the sound stands on
/// stays at full volume and the other fades, so that a sound moving across is never louder than at the center.
fn balance(pan: f32) -> [f32; 2] {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::sound::{Channels, SoundData};

    const RATE: u32 = 8_000;

    fn playback(samples: &[f32], start: VoiceStart) -> Playback {
        let data =
            SoundData::new(samples.into(), Channels::Mono, RATE).expect("the sound is valid");
        Playback::new(Source::decoded(Arc::new(data), false), &start, RATE)
    }

    fn start() -> VoiceStart {
        VoiceStart {
            bus: 0,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            fade_in_secs: 0.0,
        }
    }

    /// The left channel of `frames` frames rendered by `playback`, and whether it plays on.
    fn render(playback: &mut Playback, frames: usize) -> (Vec<f32>, bool) {
        let mut out = vec![SILENCE; frames];
        let rendered = playback.render(&mut out);
        (
            out.iter().map(|frame| frame[0]).collect(),
            rendered.is_playing,
        )
    }

    #[test]
    fn at_the_output_rate_a_sound_plays_frame_for_frame_then_ends() {
        let mut playback = playback(&[0.5, -0.25, 1.0], start());
        let (samples, is_playing) = render(&mut playback, 3);
        assert_eq!(samples, [0.5, -0.25, 1.0]);
        assert!(is_playing);
        let (tail, is_playing) = render(&mut playback, 8);
        assert!(!is_playing);
        assert!(tail.iter().all(|&sample| sample == 0.0));
    }

    #[test]
    fn at_pitch_two_every_other_frame_is_played() {
        let mut playback = playback(
            &[0.0, 0.1, 0.2, 0.3, 0.4],
            VoiceStart {
                pitch: 2.0,
                ..start()
            },
        );
        let (samples, _) = render(&mut playback, 3);
        let expected = [0.0, 0.2, 0.4];
        assert!(
            samples
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
    }

    #[test]
    fn a_fade_in_rises_from_silence() {
        let mut playback = playback(
            &[1.0; 8],
            VoiceStart {
                fade_in_secs: 4.0 / RATE as f32,
                ..start()
            },
        );
        let (samples, _) = render(&mut playback, 4);
        assert_eq!(samples, [0.25, 0.5, 0.75, 1.0]);
    }

    #[test]
    fn a_panned_voice_fades_in_the_far_ear_only() {
        let mut playback = playback(
            &[1.0; 8],
            VoiceStart {
                pan: 0.25,
                ..start()
            },
        );
        let mut out = vec![SILENCE; 2];
        playback.render(&mut out);
        assert_eq!(out[1], [0.75, 1.0]);
        playback.set_pan(-1.0, 0);
        out.fill(SILENCE);
        playback.render(&mut out);
        assert_eq!(out[1], [1.0, 0.0]);
    }

    #[test]
    fn a_stopped_voice_fades_out_then_ends() {
        let mut playback = playback(&[1.0; 64], start());
        playback.stop(2);
        let (samples, is_playing) = render(&mut playback, 8);
        assert_eq!(&samples[..2], [0.5, 0.0]);
        assert!(!is_playing);
    }
}
