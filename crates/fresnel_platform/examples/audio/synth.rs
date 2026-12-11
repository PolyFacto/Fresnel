//! Sounds made by code, for the demos that play sounds: no game audio lives in the engine's repository.

use std::f32::consts::TAU;
use std::fs;
use std::io;
use std::path::Path;

use fresnel_audio::{Channels, SoundData};

/// Frames per second of the sounds made by code.
pub const SAMPLE_RATE: u32 = 48_000;

/// The samples of `secs` seconds whose sample at each time (in seconds) is `sample`.
pub fn samples(secs: f32, mut sample: impl FnMut(f32) -> f32) -> Vec<f32> {
    let frames = (secs * SAMPLE_RATE as f32) as usize;
    (0..frames)
        .map(|frame| sample(frame as f32 / SAMPLE_RATE as f32))
        .collect()
}

/// A mono sound of `samples`, at [`SAMPLE_RATE`].
pub fn mono(samples: Vec<f32>) -> SoundData {
    SoundData::new(samples.into(), Channels::Mono, SAMPLE_RATE)
        .expect("the demo's sounds are valid")
}

/// A sine of `hz` hertz at time `t`, starting silent.
pub fn sine(hz: f32, t: f32) -> f32 {
    (TAU * hz * t).sin()
}

/// Writes `bytes` to the file at `path` in `directory`, making its directories, replacing what an earlier run
/// left.
pub fn write_file(directory: &Path, path: &str, bytes: &[u8]) -> io::Result<()> {
    let path = directory.join(path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)
}
