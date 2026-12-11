//! The demo's content, written at start: its mixer, sounds made by code, and the engine's test music. No game
//! audio lives in the engine's repository.

use std::f32::consts::TAU;
use std::fs;
use std::io;
use std::path::Path;

use fresnel_audio::{Channels, SoundData, encode_wav};
use fresnel_core::Rng;

/// Frames per second of the sounds made by code.
const SAMPLE_RATE: u32 = 48_000;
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
    let file = |path: &str, bytes: &[u8]| {
        let path = directory.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, bytes)
    };
    file(MIXER_PATH, MIXER.as_bytes())?;
    file(MUSIC_PATH, MUSIC)?;
    file(BEEP_PATH, &encode_wav(&beep()))?;
    file(NOISE_PATH, &encode_wav(&noise()))?;
    file(TICK_PATH, &encode_wav(&tick()))?;
    file(DRONE_PATH, &encode_wav(&drone()))?;
    Ok(())
}

/// A mono sound of `secs` seconds whose sample at each time (in seconds) is `sample`.
fn sound(secs: f32, mut sample: impl FnMut(f32) -> f32) -> SoundData {
    let frames = (secs * SAMPLE_RATE as f32) as usize;
    let samples = (0..frames)
        .map(|frame| sample(frame as f32 / SAMPLE_RATE as f32))
        .collect();
    SoundData::new(samples, Channels::Mono, SAMPLE_RATE).expect("the demo's sounds are valid")
}

/// A sine of `hz` hertz at time `t`, starting silent.
fn sine(hz: f32, t: f32) -> f32 {
    (TAU * hz * t).sin()
}

/// A bell-like beep: an A at 880 Hz and its octave, decaying.
fn beep() -> SoundData {
    sound(0.4, |t| {
        0.25 * (-t / 0.08).exp() * (sine(880.0, t) + 0.3 * sine(1_760.0, t))
    })
}

/// A burst of white noise, decaying: an impact.
fn noise() -> SoundData {
    let mut random = Rng::new(NOISE_SEED, 0);
    sound(0.3, |t| {
        0.3 * (-t / 0.05).exp() * random.range_f32(-1.0..1.0)
    })
}

/// A very short tick: the burst's many voices.
fn tick() -> SoundData {
    sound(0.6, |t| 0.02 * (-t / 0.1).exp() * sine(1_320.0, t))
}

/// A hum of a few harmonics, looping seamlessly over its 2 seconds: the drone whose pitch moves while it plays.
fn drone() -> SoundData {
    sound(2.0, |t| {
        0.1 * (sine(110.0, t)
            + 0.5 * sine(220.0, t)
            + 0.25 * sine(330.0, t)
            + 0.12 * sine(440.0, t))
    })
}
