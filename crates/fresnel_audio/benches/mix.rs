//! Cost of mixing voices, and of decoding Ogg Vorbis ahead of time or while it plays (ADR 0062).
//!
//! ```text
//! cargo bench -p fresnel_audio --bench mix
//! ```
//!
//! - `mix/voices/<count>`: 10 ms of output at 48 kHz (480 frames, the size of a device's buffer), `count` looping
//!   voices playing a 44.1 kHz sound at pitches spread around 1, so that every voice interpolates: the audio
//!   thread's cost per buffer, `count` times the cost of a voice over the buses' own.
//! - `mix/decode_vorbis`: the 4 seconds of the test music decoded whole, as a `Sound` loads: the cost of decoding a
//!   second of stereo Vorbis, times 4.
//! - `mix/streamed_voice`: 10 ms of output of one streamed voice, its decoding included: what streaming a music
//!   costs, on the audio thread and the device thread together.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use fresnel_assets::Asset;
use fresnel_audio::{
    Audio, Channels, OfflineOutput, PlaySettings, Sound, SoundData, StreamedSound,
};

/// Frames per second of the output.
const OUTPUT_RATE: u32 = 48_000;
/// Frames of a device's buffer: 10 ms.
const BUFFER_FRAMES: usize = 480;
/// Frames per second of the voices' sound: another rate than the output's.
const SOUND_RATE: u32 = 44_100;
/// Voice counts of `voices`: the mixer's most is 128.
const VOICE_COUNTS: [usize; 4] = [1, 16, 64, 128];
/// How far apart the voices' pitches are.
const PITCH_SPREAD: f32 = 0.01;
/// The test music.
const MUSIC: &[u8] = include_bytes!("../tests/data/tones.ogg");

/// An offline output playing `count` looping voices at spread pitches.
fn voices(count: usize) -> (Audio, OfflineOutput) {
    let (mut audio, output) = Audio::with_offline_output(OUTPUT_RATE);
    let mut settings = audio.settings().clone();
    settings.voice_limit = fresnel_audio::MAX_VOICE_LIMIT;
    audio
        .apply_settings(&settings)
        .expect("the settings are valid");
    let samples: Vec<f32> = (0..SOUND_RATE as usize * 2)
        .map(|index| (index as f32 * 0.05).sin() * 0.01)
        .collect();
    let sound = Sound::new(
        SoundData::new(samples.into(), Channels::Stereo, SOUND_RATE).expect("the sound is valid"),
    );
    for index in 0..count {
        let settings = PlaySettings {
            is_looping: true,
            pitch: 1.0 + (index as f32 - count as f32 / 2.0) * PITCH_SPREAD,
            ..PlaySettings::new("Master")
        };
        audio.play(&sound, &settings).expect("the voice plays");
    }
    (audio, output)
}

fn bench_voices(c: &mut Criterion) {
    let mut group = c.benchmark_group("mix/voices");
    let mut out = vec![[0.0; 2]; BUFFER_FRAMES];
    for count in VOICE_COUNTS {
        let (_audio, mut output) = voices(count);
        group.bench_with_input(BenchmarkId::from_parameter(count), &count, |b, _| {
            b.iter(|| {
                output.render(&mut out);
                black_box(&out);
            });
        });
    }
    group.finish();
}

fn bench_decode(c: &mut Criterion) {
    c.bench_function("mix/decode_vorbis", |b| {
        b.iter(|| Sound::decode(black_box(MUSIC)).expect("the test file is valid"));
    });
}

fn bench_streamed(c: &mut Criterion) {
    let music = StreamedSound::decode(MUSIC).expect("the test file is valid");
    let (mut audio, mut output) = Audio::with_offline_output(OUTPUT_RATE);
    audio.play_streamed(
        &music,
        &PlaySettings {
            is_looping: true,
            ..PlaySettings::new("Master")
        },
    );
    let mut out = vec![[0.0; 2]; BUFFER_FRAMES];
    c.bench_function("mix/streamed_voice", |b| {
        b.iter(|| {
            output.decode_streams();
            output.render(&mut out);
            black_box(&out);
        });
    });
}

criterion_group!(benches, bench_voices, bench_decode, bench_streamed);
criterion_main!(benches);
