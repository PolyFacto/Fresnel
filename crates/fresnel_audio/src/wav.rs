//! WAV files, read in-house (ADR 0003): integer samples of 8, 16, 24 or 32 bits, or 32-bit floats, mono or
//! stereo; and written, as 32-bit floats, for sounds made by code.

use crate::sound::{SoundData, SoundProblem};

/// The tag of RIFF files, at their start.
const RIFF_TAG: &[u8; 4] = b"RIFF";
/// The form of WAV files, after the RIFF header's size.
const WAVE_TAG: &[u8; 4] = b"WAVE";
/// The chunk describing the samples.
const FORMAT_CHUNK: &[u8; 4] = b"fmt ";
/// The chunk holding the samples.
const DATA_CHUNK: &[u8; 4] = b"data";
/// Bytes of the RIFF header: its tag, its size and the WAVE form.
const RIFF_HEADER_LEN: usize = 12;
/// Bytes of a chunk's header: its tag and its size.
const CHUNK_HEADER_LEN: usize = 8;
/// Bytes of the `fmt ` chunk's fields the engine reads, up to the bits per sample.
const FORMAT_LEN: usize = 16;
/// Bytes of an extensible `fmt ` chunk, whose real format tag starts its sub-format.
const EXTENSIBLE_FORMAT_LEN: usize = 40;
/// Where an extensible `fmt ` chunk's sub-format starts, from the chunk's start.
const SUB_FORMAT_OFFSET: usize = 24;
/// Format tag of integer samples.
const FORMAT_INTEGER: u16 = 1;
/// Format tag of floating-point samples.
const FORMAT_FLOAT: u16 = 3;
/// Format tag saying the real one is in the sub-format.
const FORMAT_EXTENSIBLE: u16 = 0xFFFE;
/// Bits in a byte.
const BITS_PER_BYTE: u16 = 8;
/// What 8-bit samples, unsigned, are centered on.
const U8_ZERO: f32 = 128.0;
/// One past the largest magnitude of 24-bit samples: 2²³.
const I24_SCALE: f32 = 8_388_608.0;
/// Bits a 24-bit sample is shifted left by to fill an `i32`, keeping its sign.
const I24_SHIFT: u32 = 8;

/// Whether `bytes` start like a WAV file.
pub(crate) fn is_wav(bytes: &[u8]) -> bool {
    bytes.len() >= RIFF_HEADER_LEN && &bytes[0..4] == RIFF_TAG && &bytes[8..12] == WAVE_TAG
}

/// The sound of a WAV file.
pub(crate) fn decode(bytes: &[u8]) -> Result<SoundData, SoundProblem> {
    if !is_wav(bytes) {
        return Err(SoundProblem::InvalidWav("no RIFF WAVE header"));
    }
    let mut format = None;
    let mut rest = &bytes[RIFF_HEADER_LEN..];
    while rest.len() >= CHUNK_HEADER_LEN {
        let tag = &rest[0..4];
        let declared_len = read_u32(rest, 4) as usize;
        let body = &rest[CHUNK_HEADER_LEN..];
        // A file written while recording may declare a data chunk longer than what was kept: read what is there.
        let body = &body[..declared_len.min(body.len())];
        if tag == FORMAT_CHUNK {
            format = Some(Format::read(body)?);
        } else if tag == DATA_CHUNK {
            let format = format.ok_or(SoundProblem::InvalidWav(
                "the data chunk comes before the fmt chunk",
            ))?;
            return format.decode(body);
        }
        // Chunks are padded to an even length.
        let padded_len = body.len() + body.len() % 2;
        rest = rest
            .get(CHUNK_HEADER_LEN + padded_len..)
            .unwrap_or_default();
    }
    Err(SoundProblem::InvalidWav("no data chunk"))
}

/// The bytes of a WAV file holding `sound`, its samples as 32-bit floats: for sounds made by code, which tools
/// and tests write as files of a game's content.
#[must_use]
pub fn encode_wav(sound: &SoundData) -> Vec<u8> {
    let channels = sound.channels().count();
    let frame_count = sound.frame_count();
    let sample_bytes = size_of::<f32>();
    let data_len = frame_count * channels * sample_bytes;
    let mut bytes =
        Vec::with_capacity(RIFF_HEADER_LEN + 2 * CHUNK_HEADER_LEN + FORMAT_LEN + data_len);
    let as_u32 = |value: usize| u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes();
    let block_align = channels * sample_bytes;
    bytes.extend_from_slice(RIFF_TAG);
    bytes.extend_from_slice(&as_u32(
        WAVE_TAG.len() + 2 * CHUNK_HEADER_LEN + FORMAT_LEN + data_len,
    ));
    bytes.extend_from_slice(WAVE_TAG);
    bytes.extend_from_slice(FORMAT_CHUNK);
    bytes.extend_from_slice(&as_u32(FORMAT_LEN));
    bytes.extend_from_slice(&FORMAT_FLOAT.to_le_bytes());
    bytes.extend_from_slice(&(channels as u16).to_le_bytes());
    bytes.extend_from_slice(&sound.sample_rate().to_le_bytes());
    bytes.extend_from_slice(&as_u32(sound.sample_rate() as usize * block_align));
    bytes.extend_from_slice(&(block_align as u16).to_le_bytes());
    bytes.extend_from_slice(&(sample_bytes as u16 * BITS_PER_BYTE).to_le_bytes());
    bytes.extend_from_slice(DATA_CHUNK);
    bytes.extend_from_slice(&as_u32(data_len));
    for index in 0..frame_count {
        let frame = sound.frame(index);
        for sample in &frame[..channels] {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
    }
    bytes
}

/// How the samples of a WAV file are stored.
#[derive(Clone, Copy, Debug)]
struct Format {
    channels: u16,
    sample_rate: u32,
    sample: SampleType,
}

/// The type of each sample.
#[derive(Clone, Copy, Debug)]
enum SampleType {
    U8,
    I16,
    I24,
    I32,
    F32,
}

impl SampleType {
    fn byte_len(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::I16 => 2,
            Self::I24 => 3,
            Self::I32 | Self::F32 => 4,
        }
    }

    /// The sample stored in `bytes`, [`byte_len`](Self::byte_len) of them, between -1 and 1.
    fn read(self, bytes: &[u8]) -> f32 {
        match self {
            Self::U8 => (f32::from(bytes[0]) - U8_ZERO) / U8_ZERO,
            Self::I16 => f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / -f32::from(i16::MIN),
            Self::I24 => {
                let widened = i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]);
                (widened >> I24_SHIFT) as f32 / I24_SCALE
            }
            Self::I32 => {
                i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32
                    / -(i32::MIN as f32)
            }
            Self::F32 => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        }
    }
}

impl Format {
    /// The format a `fmt ` chunk's `body` describes.
    fn read(body: &[u8]) -> Result<Self, SoundProblem> {
        if body.len() < FORMAT_LEN {
            return Err(SoundProblem::InvalidWav("the fmt chunk is too short"));
        }
        let mut tag = read_u16(body, 0);
        if tag == FORMAT_EXTENSIBLE {
            if body.len() < EXTENSIBLE_FORMAT_LEN {
                return Err(SoundProblem::InvalidWav(
                    "the extensible fmt chunk is too short",
                ));
            }
            tag = read_u16(body, SUB_FORMAT_OFFSET);
        }
        let channels = read_u16(body, 2);
        let sample_rate = read_u32(body, 4);
        let block_align = usize::from(read_u16(body, 12));
        let bits = read_u16(body, 14);
        let sample = match (tag, bits) {
            (FORMAT_INTEGER, 8) => SampleType::U8,
            (FORMAT_INTEGER, 16) => SampleType::I16,
            (FORMAT_INTEGER, 24) => SampleType::I24,
            (FORMAT_INTEGER, 32) => SampleType::I32,
            (FORMAT_FLOAT, 32) => SampleType::F32,
            (format, bits) => return Err(SoundProblem::UnsupportedWavSamples { format, bits }),
        };
        if block_align != usize::from(channels) * sample.byte_len() {
            return Err(SoundProblem::InvalidWav(
                "the block alignment does not match the channels and bits per sample",
            ));
        }
        Ok(Self {
            channels,
            sample_rate,
            sample,
        })
    }

    /// The sound of a `data` chunk's `body`, a trailing partial frame left out.
    fn decode(self, body: &[u8]) -> Result<SoundData, SoundProblem> {
        let channels = crate::sound::Channels::from_count(self.channels)?;
        let sample_len = self.sample.byte_len();
        let frame_len = sample_len * channels.count();
        let whole = &body[..body.len() - body.len() % frame_len];
        let samples = whole
            .chunks_exact(sample_len)
            .map(|bytes| self.sample.read(bytes))
            .collect();
        SoundData::new(samples, channels, self.sample_rate)
    }
}

/// The little-endian `u16` at `offset` of `bytes`, which holds it.
fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

/// The little-endian `u32` at `offset` of `bytes`, which holds it.
fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Channels;

    /// A WAV file of `channels` channels at 8 kHz, its samples of type `tag` and `bits` given as `data`.
    fn wav(tag: u16, channels: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let block_align = channels * bits / BITS_PER_BYTE;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(RIFF_TAG);
        bytes.extend_from_slice(&0_u32.to_le_bytes());
        bytes.extend_from_slice(WAVE_TAG);
        // A chunk the reader skips, odd-sized to check its padding.
        bytes.extend_from_slice(b"LIST");
        bytes.extend_from_slice(&3_u32.to_le_bytes());
        bytes.extend_from_slice(&[1, 2, 3, 0]);
        bytes.extend_from_slice(FORMAT_CHUNK);
        bytes.extend_from_slice(&(FORMAT_LEN as u32).to_le_bytes());
        bytes.extend_from_slice(&tag.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&8_000_u32.to_le_bytes());
        bytes.extend_from_slice(&(8_000 * u32::from(block_align)).to_le_bytes());
        bytes.extend_from_slice(&block_align.to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(DATA_CHUNK);
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(data);
        bytes
    }

    fn samples(sound: &SoundData) -> Vec<f32> {
        (0..sound.frame_count())
            .map(|index| sound.frame(index)[0])
            .collect()
    }

    #[test]
    fn integer_samples_of_every_size_read_between_minus_one_and_one() {
        let cases: [(u16, Vec<u8>); 4] = [
            (8, vec![0, 128, 192]),
            (
                16,
                [i16::MIN, 0, 16_384]
                    .iter()
                    .flat_map(|s| s.to_le_bytes())
                    .collect(),
            ),
            (24, vec![0, 0, 0x80, 0, 0, 0, 0, 0, 0x40]),
            (
                32,
                [i32::MIN, 0, 1 << 30]
                    .iter()
                    .flat_map(|s| s.to_le_bytes())
                    .collect(),
            ),
        ];
        for (bits, data) in cases {
            let sound = decode(&wav(FORMAT_INTEGER, 1, bits, &data)).expect("the file is valid");
            assert_eq!(samples(&sound), [-1.0, 0.0, 0.5], "{bits} bits");
        }
    }

    #[test]
    fn stereo_float_samples_keep_their_channels() {
        let data: Vec<u8> = [0.25_f32, -0.75]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let sound = decode(&wav(FORMAT_FLOAT, 2, 32, &data)).expect("the file is valid");
        assert_eq!(sound.channels(), Channels::Stereo);
        assert_eq!(sound.sample_rate(), 8_000);
        assert_eq!(sound.frame(0), [0.25, -0.75]);
    }

    #[test]
    fn a_trailing_partial_frame_is_left_out() {
        let sound = decode(&wav(FORMAT_INTEGER, 1, 16, &[0, 0, 0])).expect("the file is valid");
        assert_eq!(sound.frame_count(), 1);
    }

    #[test]
    fn unsupported_samples_are_named() {
        let result = decode(&wav(FORMAT_FLOAT, 1, 64, &[0; 8]));
        assert!(matches!(
            result,
            Err(SoundProblem::UnsupportedWavSamples {
                format: FORMAT_FLOAT,
                bits: 64
            })
        ));
    }

    #[test]
    fn more_than_two_channels_are_refused() {
        let result = decode(&wav(FORMAT_INTEGER, 6, 16, &[0; 12]));
        assert!(matches!(result, Err(SoundProblem::UnsupportedChannels(6))));
    }

    #[test]
    fn a_file_without_data_is_refused() {
        let mut bytes = wav(FORMAT_INTEGER, 1, 16, &[]);
        bytes.truncate(bytes.len() - CHUNK_HEADER_LEN);
        assert!(matches!(decode(&bytes), Err(SoundProblem::InvalidWav(_))));
    }

    #[test]
    fn a_written_sound_reads_back_the_same() {
        let sound = SoundData::new(Box::new([0.5, -0.25, 1.0, 0.0]), Channels::Stereo, 44_100)
            .expect("the sound is valid");
        assert_eq!(
            decode(&encode_wav(&sound)).expect("the file is valid"),
            sound
        );
    }
}
