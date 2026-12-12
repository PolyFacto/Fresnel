//! The hole's sounds and music (docs/architecture/audio.md): made by code at each start, since no game audio lives in the
//! engine's repository, and played by the presentation's script `content/scripts/sounds.luau`, which the founder
//! tunes while the demo runs. The listener stands where the camera looks, its right the screen's right.

use std::error::Error;
use std::path::Path;

use fresnel_app::App;
use fresnel_assets::{VirtualFileSystem, VirtualPath};
use fresnel_audio::{Audio, Listener, SoundData, encode_wav};
use fresnel_core::Rng;
use fresnel_core::math::Vec2;
use fresnel_ecs::{Res, ResMut};
use fresnel_render::Camera;

use crate::music::music;
use crate::synth::{SAMPLE_RATE, mono, samples, sine, write_file};

/// Where the sounds are written, then mounted under the demo's own content: a WAV or Ogg file of the same name in
/// `examples/minigolf_kit/content/sounds/` replaces one (keep it out of the repository).
const SOUNDS_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/minigolf_kit/sounds"
);
/// The mixer's settings, in the demo's content.
const MIXER: &str = "audio/mixer.ron";
/// The loudest sample of every sound: -15 dBFS, quiet on purpose, as the demo is heard in headphones.
const PEAK: f32 = 0.18;
/// Seed of the sounds' noise.
const NOISE_SEED: u64 = 11;

/// How long the rolling loops last, in seconds, and how long their end fades into their start, so that they loop
/// without a seam.
const ROLL_SECS: f32 = 2.0;
const LOOP_FADE_SECS: f32 = 0.1;
/// How bright the rolling sounds are: the frequencies of their noise kept, in hertz. Felt is dull, wood rattles.
const FELT_ROLL_HZ: f32 = 350.0;
const WOOD_ROLL_LOW_HZ: f32 = 400.0;
const WOOD_ROLL_HIGH_HZ: f32 = 2_500.0;

/// Writes the hole's sounds into the directory [`mount`] mounts: once per run, since writing them again would
/// reload them in every app whose content holds them.
pub fn write() -> Result<(), Box<dyn Error>> {
    let directory = Path::new(SOUNDS_DIR);
    let mut noise = Rng::new(NOISE_SEED, 0);
    let sounds: [(&str, SoundData); 8] = [
        ("sounds/roll_felt.wav", roll_felt(&mut noise)),
        ("sounds/roll_wood.wav", roll_wood(&mut noise)),
        ("sounds/hit_felt.wav", hit_felt(&mut noise)),
        ("sounds/hit_wood.wav", hit_wood(&mut noise)),
        ("sounds/hit_stone.wav", hit_stone(&mut noise)),
        ("sounds/putt.wav", putt(&mut noise)),
        ("sounds/cup.wav", cup()),
        ("sounds/music.wav", music()),
    ];
    for (path, sound) in &sounds {
        write_file(directory, path, &encode_wav(sound))?;
    }
    Ok(())
}

/// Mounts the hole's sounds, written by [`write`], in `content`, under the layers mounted after.
pub fn mount(content: &mut VirtualFileSystem) -> Result<(), Box<dyn Error>> {
    content.mount_directory("sounds", SOUNDS_DIR)?;
    Ok(())
}

/// Adds the audio to the app's presentation, its listener following the camera.
pub fn add(app: &mut App) -> Result<(), Box<dyn Error>> {
    fresnel_audio::add_audio(app, &VirtualPath::new(MIXER)?)?;
    Ok(())
}

/// Presentation: the listener stands where the camera looks, on the ground, and hears on its right what is on the
/// right of the screen.
pub fn follow_camera(camera: Res<Camera>, mut audio: ResMut<Audio>) {
    audio.set_listener(Listener {
        position: camera.target,
        right: camera.angle.ground_direction(Vec2::X).extend(0.0),
    });
}

/// A ball rolling on felt: dull rumbling noise.
fn roll_felt(noise: &mut Rng) -> SoundData {
    let mut low = LowPass::new(FELT_ROLL_HZ);
    let mut lower = LowPass::new(FELT_ROLL_HZ);
    looping(samples(ROLL_SECS + LOOP_FADE_SECS, |_| {
        lower.next(low.next(white(noise)))
    }))
}

/// A ball rolling on wood: a brighter rattle, the noise between two frequencies.
fn roll_wood(noise: &mut Rng) -> SoundData {
    let mut low = LowPass::new(WOOD_ROLL_LOW_HZ);
    let mut high = LowPass::new(WOOD_ROLL_HIGH_HZ);
    looping(samples(ROLL_SECS + LOOP_FADE_SECS, |_| {
        let sample = white(noise);
        high.next(sample) - low.next(sample)
    }))
}

/// A ball landing on felt: a soft, low thud.
fn hit_felt(noise: &mut Rng) -> SoundData {
    let mut dull = LowPass::new(FELT_ROLL_HZ);
    peaking(samples(0.15, |t| {
        decay(t, 0.03) * sine(90.0, t) + 0.5 * decay(t, 0.01) * dull.next(white(noise))
    }))
}

/// A ball against a wooden rail: a hollow knock.
fn hit_wood(noise: &mut Rng) -> SoundData {
    peaking(samples(0.25, |t| {
        decay(t, 0.04) * sine(700.0, t)
            + 0.5 * decay(t, 0.02) * sine(1_730.0, t)
            + 0.3 * decay(t, 0.003) * white(noise)
    }))
}

/// A ball against stone: a short, high clack.
fn hit_stone(noise: &mut Rng) -> SoundData {
    peaking(samples(0.2, |t| {
        decay(t, 0.02) * sine(2_400.0, t)
            + 0.6 * decay(t, 0.012) * sine(3_900.0, t)
            + 0.3 * decay(t, 0.002) * white(noise)
    }))
}

/// The putter hitting the ball: a click and a little thump.
fn putt(noise: &mut Rng) -> SoundData {
    peaking(samples(0.15, |t| {
        decay(t, 0.002) * white(noise)
            + 0.6 * decay(t, 0.015) * sine(1_200.0, t)
            + 0.4 * decay(t, 0.03) * sine(180.0, t)
    }))
}

/// The ball dropping into the cup: a hollow plonk, then the ball rattling at the bottom.
fn cup() -> SoundData {
    /// When the ball bounces at the bottom of the cup, in seconds, each quieter.
    const RATTLES_SECS: [f32; 3] = [0.07, 0.13, 0.17];
    peaking(samples(0.5, |t| {
        let plonk = decay(t, 0.08) * (sine(350.0, t) + 0.6 * sine(880.0, t));
        let rattles: f32 = RATTLES_SECS
            .iter()
            .enumerate()
            .filter(|&(_, &at)| t >= at)
            .map(|(index, &at)| {
                0.3 / (index + 1) as f32 * decay(t - at, 0.01) * sine(2_000.0, t - at)
            })
            .sum();
        plonk + rattles
    }))
}

/// `exp(-t / secs)`: a sound dying away, by a factor e every `secs` seconds.
pub fn decay(t: f32, secs: f32) -> f32 {
    (-t / secs).exp()
}

/// A sample of white noise.
fn white(noise: &mut Rng) -> f32 {
    noise.range_f32(-1.0..1.0)
}

/// `samples` brought to [`PEAK`], as a sound.
pub fn peaking(mut samples: Vec<f32>) -> SoundData {
    let loudest = samples
        .iter()
        .fold(0.0_f32, |loudest, sample| loudest.max(sample.abs()));
    if loudest > 0.0 {
        for sample in &mut samples {
            *sample *= PEAK / loudest;
        }
    }
    mono(samples)
}

/// `samples`, longer than [`ROLL_SECS`] by [`LOOP_FADE_SECS`], as a sound of [`ROLL_SECS`] that loops without a
/// seam: its start fades in from what follows its end, so that its end runs on into its start.
fn looping(mut samples: Vec<f32>) -> SoundData {
    let fade = (LOOP_FADE_SECS * SAMPLE_RATE as f32) as usize;
    let length = samples.len() - fade;
    for index in 0..fade {
        let blend = index as f32 / fade as f32;
        samples[index] = samples[index] * blend + samples[length + index] * (1.0 - blend);
    }
    samples.truncate(length);
    peaking(samples)
}

/// A one-pole low-pass filter: keeps the frequencies below its cutoff, softens those above.
struct LowPass {
    /// How far the output moves towards the input at each sample.
    blend: f32,
    output: f32,
}

impl LowPass {
    fn new(cutoff_hz: f32) -> Self {
        let step = std::f32::consts::TAU * cutoff_hz / SAMPLE_RATE as f32;
        Self {
            blend: step / (step + 1.0),
            output: 0.0,
        }
    }

    fn next(&mut self, input: f32) -> f32 {
        self.output += (input - self.output) * self.blend;
        self.output
    }
}
