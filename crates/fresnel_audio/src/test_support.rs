//! What the crate's tests share.

use fresnel_assets::Asset;

use crate::{Channels, OfflineOutput, Sound, SoundData, StreamedSound};

/// Frames per second of the tests' sounds and outputs.
pub(crate) const RATE: u32 = 48_000;
/// A tenth of a second of output: longer than any smoothing of the mixer.
const SETTLE_FRAMES: usize = 4_800;

/// The test music: 4 seconds of arpeggiated chords, stereo at 48 kHz, made by `tests/data/tones.py`.
pub(crate) const TONES_OGG: &[u8] = include_bytes!("../tests/data/tones.ogg");

/// The test music, decoded and streamed.
pub(crate) struct Tones {
    pub(crate) decoded: Sound,
    pub(crate) streamed: StreamedSound,
}

pub(crate) fn tones() -> Tones {
    Tones {
        decoded: Sound::decode(TONES_OGG).expect("the test file is valid"),
        streamed: StreamedSound::decode(TONES_OGG).expect("the test file is valid"),
    }
}

/// A mono sound holding `level` for a second.
pub(crate) fn steady(level: f32) -> SoundData {
    SoundData::new(vec![level; RATE as usize].into(), Channels::Mono, RATE)
        .expect("the sound is valid")
}

/// Both ears of `output` once the mix has settled.
pub(crate) fn settled_frame(output: &mut OfflineOutput) -> [f32; 2] {
    let mut out = vec![[0.0; 2]; SETTLE_FRAMES];
    output.render(&mut out);
    out.last().copied().unwrap_or_default()
}
