//! Ogg Vorbis files, decoded by `lewton` (ADR 0003): whole, ahead of time, or packet by packet for streaming.

use std::io::Cursor;
use std::sync::Arc;

use lewton::inside_ogg::OggStreamReader;
use lewton::samples::InterleavedSamples;

use crate::sound::{Channels, SoundData, SoundProblem};

/// The tag of Ogg pages, at the start of every Ogg file.
const OGG_TAG: &[u8; 4] = b"OggS";

/// Whether `bytes` start like an Ogg file.
pub(crate) fn is_ogg(bytes: &[u8]) -> bool {
    bytes.starts_with(OGG_TAG)
}

/// The whole sound of an Ogg Vorbis file, decoded.
pub(crate) fn decode(bytes: &[u8]) -> Result<SoundData, SoundProblem> {
    let mut decoder = Decoder::new(Cursor::new(bytes))?;
    let mut samples = Vec::new();
    while let Some(packet) = decoder.next_packet()? {
        samples.extend_from_slice(&packet);
    }
    SoundData::new(samples.into(), decoder.channels, decoder.sample_rate)
}

/// A Vorbis stream decoded packet by packet, from bytes held in memory.
pub(crate) struct Decoder<R: AsRef<[u8]>> {
    reader: OggStreamReader<Cursor<R>>,
    channels: Channels,
    /// Frames per second.
    sample_rate: u32,
}

/// The decoder of a streamed sound, reading its file's bytes shared with the sound.
pub(crate) type StreamDecoder = Decoder<Arc<[u8]>>;

impl<R: AsRef<[u8]>> Decoder<R> {
    /// A decoder reading the file in `bytes` from its start, once its headers are read.
    pub(crate) fn new(bytes: Cursor<R>) -> Result<Self, SoundProblem> {
        let reader = OggStreamReader::new(bytes).map_err(SoundProblem::Vorbis)?;
        let channels = Channels::from_count(u16::from(reader.ident_hdr.audio_channels))?;
        let sample_rate = reader.ident_hdr.audio_sample_rate;
        if sample_rate == 0 {
            return Err(SoundProblem::InvalidSampleRate);
        }
        Ok(Self {
            reader,
            channels,
            sample_rate,
        })
    }

    /// The stream's channels.
    pub(crate) fn channels(&self) -> Channels {
        self.channels
    }

    /// Frames per second.
    pub(crate) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The samples of the next packet, interleaved, or `None` at the end of the stream. A packet may hold no
    /// sample (the first one never does).
    pub(crate) fn next_packet(&mut self) -> Result<Option<Vec<f32>>, SoundProblem> {
        let packet = self
            .reader
            .read_dec_packet_generic::<InterleavedSamples<f32>>()
            .map_err(SoundProblem::Vorbis)?;
        Ok(packet.map(|packet| packet.samples))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TONES_OGG;

    #[test]
    fn the_test_file_decodes_whole() {
        let sound = decode(TONES_OGG).expect("the test file is valid");
        assert_eq!(sound.channels(), Channels::Stereo);
        assert_eq!(sound.sample_rate(), 48_000);
        assert!(sound.frame_count() > 0);
    }

    #[test]
    fn a_file_cut_in_its_headers_is_refused() {
        assert!(matches!(
            decode(&TONES_OGG[..16]),
            Err(SoundProblem::Vorbis(_))
        ));
    }
}
