//! Sounds decoded ahead of time: their frames, ready to play.

use std::fmt;
use std::sync::Arc;

use fresnel_assets::Asset;

use crate::{vorbis, wav};

/// One frame of the mix: the left sample, then the right one.
pub(crate) type Frame = [f32; 2];

/// How many channels a sound has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channels {
    /// One channel, played the same in both ears.
    Mono,
    /// Two channels, left then right.
    Stereo,
}

impl Channels {
    /// The channels of a file declaring `count` of them, or why the engine cannot play it.
    pub(crate) fn from_count(count: u16) -> Result<Self, SoundProblem> {
        match count {
            1 => Ok(Self::Mono),
            2 => Ok(Self::Stereo),
            _ => Err(SoundProblem::UnsupportedChannels(count)),
        }
    }

    /// How many samples one frame of the sound holds.
    #[must_use]
    pub const fn count(self) -> usize {
        match self {
            Self::Mono => 1,
            Self::Stereo => 2,
        }
    }

    /// The frame of the mix made of one frame of the sound, `samples` holding exactly [`count`](Self::count)
    /// samples: a mono sample goes to both ears, as recorded.
    pub(crate) fn frame(self, samples: &[f32]) -> Frame {
        match self {
            Self::Mono => [samples[0], samples[0]],
            Self::Stereo => [samples[0], samples[1]],
        }
    }
}

/// The samples of a sound, decoded, as a voice reads them.
#[derive(Debug, PartialEq)]
pub struct SoundData {
    /// The frames' samples, interleaved (left then right for a stereo sound), between -1 and 1.
    samples: Box<[f32]>,
    channels: Channels,
    /// Frames per second.
    sample_rate: u32,
}

impl SoundData {
    /// A sound made of `samples`, interleaved as `channels` says and played at `sample_rate` frames per second.
    ///
    /// # Errors
    ///
    /// [`SoundProblem::InvalidSampleRate`] if `sample_rate` is zero, and [`SoundProblem::PartialFrame`] if
    /// `samples` does not hold a whole number of frames.
    pub fn new(
        samples: Box<[f32]>,
        channels: Channels,
        sample_rate: u32,
    ) -> Result<Self, SoundProblem> {
        if sample_rate == 0 {
            return Err(SoundProblem::InvalidSampleRate);
        }
        if !samples.len().is_multiple_of(channels.count()) {
            return Err(SoundProblem::PartialFrame);
        }
        Ok(Self {
            samples,
            channels,
            sample_rate,
        })
    }

    /// The sound's channels.
    #[must_use]
    pub fn channels(&self) -> Channels {
        self.channels
    }

    /// Frames per second.
    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// How many frames the sound lasts.
    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.samples.len() / self.channels.count()
    }

    /// How long the sound lasts, in seconds.
    #[must_use]
    pub fn duration_secs(&self) -> f64 {
        self.frame_count() as f64 / f64::from(self.sample_rate)
    }

    /// The frame at `index`, which must be below [`frame_count`](Self::frame_count).
    pub(crate) fn frame(&self, index: usize) -> Frame {
        let count = self.channels.count();
        self.channels
            .frame(&self.samples[index * count..(index + 1) * count])
    }
}

/// A sound decoded ahead of time, ready to play at once and as often as needed: what most sounds of a game are.
///
/// Read from a WAV file (integer samples of 8, 16, 24 or 32 bits, or 32-bit floats) or an Ogg Vorbis file, mono
/// or stereo, at any sample rate: the format is told by the file's first bytes, not its name. Decoded, a sound
/// takes 4 bytes per sample: a minute of stereo at 48 kHz takes 23 MB, so long music is better
/// [streamed](crate::StreamedSound).
///
/// A sound is cheap to clone: its frames are shared. A voice playing it keeps them until it ends, even when the
/// sound reloads.
#[derive(Clone, Debug)]
pub struct Sound(Arc<SoundData>);

impl Sound {
    /// The sound of `data`, made in code rather than read from a file.
    #[must_use]
    pub fn new(data: SoundData) -> Self {
        Self(Arc::new(data))
    }

    /// Its frames.
    #[must_use]
    pub fn data(&self) -> &SoundData {
        &self.0
    }

    /// Its frames, shared, for a voice.
    pub(crate) fn shared(&self) -> &Arc<SoundData> {
        &self.0
    }
}

impl Asset for Sound {
    type Error = SoundProblem;

    fn decode(bytes: &[u8]) -> Result<Self, SoundProblem> {
        let data = if wav::is_wav(bytes) {
            wav::decode(bytes)?
        } else if vorbis::is_ogg(bytes) {
            vorbis::decode(bytes)?
        } else {
            return Err(SoundProblem::UnknownFormat);
        };
        Ok(Self::new(data))
    }
}

/// Why a file is not a sound the engine can play.
#[derive(Debug)]
#[non_exhaustive]
pub enum SoundProblem {
    /// The file is neither a WAV file nor an Ogg file.
    UnknownFormat,
    /// The file is not an Ogg file, the only kind that streams.
    NotStreamable,
    /// The WAV file is not valid: what is wrong with it.
    InvalidWav(&'static str),
    /// The WAV file holds samples the engine does not read: its format tag and bits per sample.
    UnsupportedWavSamples {
        /// The format tag of its `fmt ` chunk: 1 for integers, 3 for floats.
        format: u16,
        /// Bits per sample.
        bits: u16,
    },
    /// The sound has more channels than two (or none).
    UnsupportedChannels(u16),
    /// The sound declares zero frames per second.
    InvalidSampleRate,
    /// The samples do not make a whole number of frames.
    PartialFrame,
    /// The Ogg file is not valid Vorbis.
    Vorbis(lewton::VorbisError),
}

impl fmt::Display for SoundProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat => write!(f, "not a WAV or Ogg Vorbis file"),
            Self::NotStreamable => write!(f, "not an Ogg Vorbis file: only those stream"),
            Self::InvalidWav(reason) => write!(f, "invalid WAV file: {reason}"),
            Self::UnsupportedWavSamples { format, bits } => write!(
                f,
                "WAV samples of format {format} with {bits} bits are not supported: use 8, 16, 24 or 32-bit \
                 integers, or 32-bit floats"
            ),
            Self::UnsupportedChannels(count) => write!(
                f,
                "{count} channels are not supported: sounds are mono or stereo"
            ),
            Self::InvalidSampleRate => write!(f, "the sample rate is zero"),
            Self::PartialFrame => write!(f, "the samples do not make whole frames"),
            Self::Vorbis(error) => write!(f, "invalid Ogg Vorbis file: {error}"),
        }
    }
}

impl std::error::Error for SoundProblem {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Vorbis(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mono_frame_plays_the_same_in_both_ears() {
        let data = SoundData::new(Box::new([0.25, -0.5]), Channels::Mono, 8_000)
            .expect("the sound is valid");
        assert_eq!(data.frame_count(), 2);
        assert_eq!(data.frame(1), [-0.5, -0.5]);
    }

    #[test]
    fn stereo_samples_must_make_whole_frames() {
        let result = SoundData::new(Box::new([0.0; 3]), Channels::Stereo, 8_000);
        assert!(matches!(result, Err(SoundProblem::PartialFrame)));
    }

    #[test]
    fn a_file_of_another_format_is_refused() {
        assert!(matches!(
            Sound::decode(b"PNG not a sound"),
            Err(SoundProblem::UnknownFormat)
        ));
    }
}
