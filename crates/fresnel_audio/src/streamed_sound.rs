//! Sounds decoded while they play: long music, kept compressed in memory.

use std::io::Cursor;
use std::sync::Arc;

use fresnel_assets::Asset;

use crate::sound::{Channels, SoundProblem};
use crate::vorbis::{self, StreamDecoder};

/// A sound decoded while it plays, a little ahead of the voice playing it: long music, whose decoded frames
/// would take tens of megabytes. It stays compressed in memory, about twenty times smaller (a 3-minute stereo music
/// takes about 3 MB instead of 69 MB decoded), for a decoding cost while it plays (ADR 0062).
///
/// Read from an Ogg Vorbis file, mono or stereo. Each voice playing it decodes it on its own, from its start.
/// A streamed sound is cheap to clone: its bytes are shared.
#[derive(Clone, Debug)]
pub struct StreamedSound {
    /// The whole Ogg file.
    bytes: Arc<[u8]>,
    channels: Channels,
    /// Frames per second.
    sample_rate: u32,
}

impl StreamedSound {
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

    /// A decoder of the sound, from its start.
    pub(crate) fn decoder(&self) -> Result<StreamDecoder, SoundProblem> {
        StreamDecoder::new(Cursor::new(Arc::clone(&self.bytes)))
    }
}

/// The file's headers are read to check it; its sound is decoded while it plays.
impl Asset for StreamedSound {
    type Error = SoundProblem;

    fn decode(bytes: &[u8]) -> Result<Self, SoundProblem> {
        if !vorbis::is_ogg(bytes) {
            return Err(SoundProblem::NotStreamable);
        }
        let headers = vorbis::Decoder::new(Cursor::new(bytes))?;
        Ok(Self {
            bytes: bytes.into(),
            channels: headers.channels(),
            sample_rate: headers.sample_rate(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TONES_OGG;

    #[test]
    fn an_ogg_file_streams() {
        let sound = StreamedSound::decode(TONES_OGG).expect("the test file is valid");
        assert_eq!(sound.channels(), Channels::Stereo);
        assert_eq!(sound.sample_rate(), 48_000);
    }

    #[test]
    fn only_ogg_files_stream() {
        assert!(matches!(
            StreamedSound::decode(b"RIFF....WAVE"),
            Err(SoundProblem::NotStreamable)
        ));
    }
}
