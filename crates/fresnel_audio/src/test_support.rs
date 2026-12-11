//! What the crate's tests share.

use fresnel_assets::Asset;

use crate::{Sound, StreamedSound};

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
