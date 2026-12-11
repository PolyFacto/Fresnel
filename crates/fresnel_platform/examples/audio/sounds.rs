//! The demo's content, written at start: its mixer, sounds made by code, and the engine's test music. No game
//! audio lives in the engine's repository.

use std::io;
use std::path::Path;

use fresnel_audio::{SoundData, encode_wav};
use fresnel_core::Rng;

use crate::synth::{mono, samples, sine, write_file};

/// Seed of the noise burst's samples.
const NOISE_SEED: u64 = 7;

/// The mixer: the buses of a typical game, and few voices, so that the burst (3) shows the limit. Quiet on
/// purpose: the demo is heard in headphones.
const MIXER: &str = r#"Mixer(
    voice_limit: 24,
    buses: [
        (name: "Master", volume: 0.5),
        (name: "Music", parent: "Master", volume: 0.5),
        (name: "SFX", parent: "Master"),
        (name: "Ambience", parent: "Master", volume: 0.5),
        (name: "UI", parent: "Master"),
    ],
)
"#;

/// The engine's test music, 4 seconds of arpeggiated chords that loop (`fresnel_audio/tests/data/tones.py`).
const MUSIC: &[u8] = include_bytes!("../../../fresnel_audio/tests/data/tones.ogg");

/// The content's paths, as the virtual file system reads them.
pub const MIXER_PATH: &str = "audio/mixer.ron";
pub const BEEP_PATH: &str = "sounds/beep.wav";
pub const NOISE_PATH: &str = "sounds/noise.wav";
pub const TICK_PATH: &str = "sounds/tick.wav";
pub const DRONE_PATH: &str = "sounds/drone.wav";
pub const MUSIC_PATH: &str = "music/tones.ogg";

/// Writes the demo's content into `directory`, replacing what an earlier run left.
pub fn write(directory: &Path) -> io::Result<()> {
    let file = |path: &str, bytes: &[u8]| write_file(directory, path, bytes);
    file(MIXER_PATH, MIXER.as_bytes())?;
    file(MUSIC_PATH, MUSIC)?;
    file(BEEP_PATH, &encode_wav(&beep()))?;
    file(NOISE_PATH, &encode_wav(&noise()))?;
    file(TICK_PATH, &encode_wav(&tick()))?;
    file(DRONE_PATH, &encode_wav(&drone()))?;
    Ok(())
}

/// A bell-like beep: an A at 880 Hz and its octave, decaying.
fn beep() -> SoundData {
    mono(samples(0.4, |t| {
        0.25 * (-t / 0.08).exp() * (sine(880.0, t) + 0.3 * sine(1_760.0, t))
    }))
}

/// A burst of white noise, decaying: an impact.
fn noise() -> SoundData {
    let mut random = Rng::new(NOISE_SEED, 0);
    mono(samples(0.3, |t| {
        0.3 * (-t / 0.05).exp() * random.range_f32(-1.0..1.0)
    }))
}

/// A very short tick: the burst's many voices.
fn tick() -> SoundData {
    mono(samples(0.6, |t| 0.02 * (-t / 0.1).exp() * sine(1_320.0, t)))
}

/// A hum of a few harmonics, looping seamlessly over its 2 seconds: the drone whose pitch moves while it plays.
fn drone() -> SoundData {
    mono(samples(2.0, |t| {
        0.1 * (sine(110.0, t)
            + 0.5 * sine(220.0, t)
            + 0.25 * sine(330.0, t)
            + 0.12 * sine(440.0, t))
    }))
}
