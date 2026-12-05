//! Tests of the audio: WAV files written to a temporary folder, loaded by the assets, and played
//! on the silent output, which advances the sounds without a device.

use std::sync::Arc;
use std::time::{Duration, Instant};

use fresnel_assets::{Asset, AssetConfig, Assets, Handle, LoadState};
use fresnel_audio::{
    Audio, PlaySound, Sound, SoundLoader, SoundState, StreamedSound, StreamedSoundLoader,
};
use fresnel_ecs::World;
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::WorldPos;
use fresnel_spatial::Position;
use tempfile::TempDir;

/// How long a test waits for an asset to load.
const LOAD_TIMEOUT: Duration = Duration::from_secs(10);
/// The pause between two updates of the assets while a test waits.
const POLL_INTERVAL: Duration = Duration::from_millis(10);
/// The sample rate of the WAV files of the tests.
const SAMPLE_RATE_HZ: u32 = 8_000;
/// How long the sounds of the tests last.
const SOUND_DURATION: Duration = Duration::from_millis(500);
/// The time of a frame of the tests.
const FRAME: Duration = Duration::from_millis(100);

/// Assets read from a temporary folder, deleted with them, and a world with no entity.
struct Test {
    assets: Assets,
    folder: TempDir,
    world: World,
    audio: Audio,
}

impl Test {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let jobs = Arc::new(JobSystem::new(JobConfig::default()).unwrap());
        let mut assets = Assets::new(jobs, AssetConfig::new(folder.path())).unwrap();
        assets.register_loader(SoundLoader);
        assets.register_loader(StreamedSoundLoader);
        Self {
            assets,
            folder,
            world: World::new(),
            audio: Audio::silent(),
        }
    }

    /// Writes a mono 16-bit WAV file of a tone lasting `duration` to `name`.
    fn write_wav(&self, name: &str, duration: Duration) {
        let samples =
            u32::try_from(u128::from(SAMPLE_RATE_HZ) * duration.as_millis() / 1000).unwrap();
        let data_size = samples * 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_size).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        // PCM, one channel.
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&SAMPLE_RATE_HZ.to_le_bytes());
        bytes.extend_from_slice(&(SAMPLE_RATE_HZ * 2).to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        for index in 0..samples {
            // A square wave, loud enough to be heard if it were played.
            let sample: i16 = if index / 10 % 2 == 0 { 8_000 } else { -8_000 };
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(self.folder.path().join(name), bytes).unwrap();
    }

    /// Loads `name` as a `T`, and waits until it is loaded or failed.
    fn load<T: Asset>(&mut self, name: &str) -> Handle<T> {
        let handle = self.assets.load::<T>(name);
        let start = Instant::now();
        while self.assets.state(handle) == LoadState::Loading {
            assert!(start.elapsed() < LOAD_TIMEOUT, "`{name}` did not load");
            std::thread::sleep(POLL_INTERVAL);
            self.assets.update();
        }
        handle
    }

    /// A sound of `SOUND_DURATION`, loaded.
    fn sound(&mut self) -> Handle<Sound> {
        self.write_wav("tone.wav", SOUND_DURATION);
        self.load("tone.wav")
    }

    /// Runs the update of the audio after `frames` frames of `FRAME`.
    fn run(&mut self, frames: u32) {
        for _ in 0..frames {
            self.audio.update(&self.world, &self.assets, FRAME, 1.0);
        }
    }
}

/// The number of frames that outlast `duration`, by a margin of a frame.
fn frames_after(duration: Duration) -> u32 {
    u32::try_from(duration.as_millis() / FRAME.as_millis()).unwrap() + 2
}

#[test]
fn the_loaders_read_wav_files() {
    let mut test = Test::new();
    test.write_wav("tone.wav", SOUND_DURATION);
    let sound = test.load::<Sound>("tone.wav");
    let streamed = test.load::<StreamedSound>("tone.wav");
    assert_eq!(test.assets.get(sound).unwrap().duration(), SOUND_DURATION);
    assert_eq!(
        test.assets.get(streamed).unwrap().duration(),
        SOUND_DURATION
    );
}

#[test]
fn the_loaders_reject_what_is_not_a_sound() {
    let mut test = Test::new();
    std::fs::write(test.folder.path().join("noise.wav"), b"not a sound").unwrap();
    let sound = test.load::<Sound>("noise.wav");
    let streamed = test.load::<StreamedSound>("noise.wav");
    assert_eq!(test.assets.state(sound), LoadState::Failed);
    assert_eq!(test.assets.state(streamed), LoadState::Failed);
}

#[test]
fn a_sound_played_once_stops_after_its_duration() {
    let mut test = Test::new();
    let sound = test.sound();
    let id = test.audio.play(PlaySound::new(sound));
    assert_eq!(test.audio.state(id), SoundState::Loading);
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Playing);
    test.run(frames_after(SOUND_DURATION));
    assert_eq!(test.audio.state(id), SoundState::Stopped);
}

#[test]
fn a_looped_sound_plays_until_it_is_stopped() {
    let mut test = Test::new();
    let sound = test.sound();
    let id = test.audio.play(PlaySound::new(sound).looped());
    test.run(frames_after(SOUND_DURATION * 3));
    assert_eq!(test.audio.state(id), SoundState::Playing);
    test.audio.stop(id);
    assert_eq!(test.audio.state(id), SoundState::Stopped);
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Stopped);
}

#[test]
fn a_streamed_sound_plays_and_stops() {
    let mut test = Test::new();
    test.write_wav("music.wav", SOUND_DURATION);
    let music = test.load::<StreamedSound>("music.wav");
    let id = test.audio.play(PlaySound::new(music).looped());
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Playing);
    test.audio.stop(id);
    assert_eq!(test.audio.state(id), SoundState::Stopped);
}

#[test]
fn a_sound_waits_for_its_asset() {
    let mut test = Test::new();
    test.write_wav("late.wav", SOUND_DURATION);
    let sound = test.assets.load::<Sound>("late.wav");
    let id = test.audio.play(PlaySound::new(sound));
    let start = Instant::now();
    while test.assets.state(sound) == LoadState::Loading {
        assert!(start.elapsed() < LOAD_TIMEOUT, "the sound did not load");
        test.run(1);
        assert_eq!(test.audio.state(id), SoundState::Loading);
        std::thread::sleep(POLL_INTERVAL);
        test.assets.update();
    }
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Playing);
}

#[test]
fn a_sound_whose_asset_fails_never_plays() {
    let mut test = Test::new();
    let missing = test.load::<Sound>("missing.wav");
    let id = test.audio.play(PlaySound::new(missing));
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Stopped);
}

#[test]
fn a_stopped_identifier_never_names_another_sound() {
    let mut test = Test::new();
    let sound = test.sound();
    let first = test.audio.play(PlaySound::new(sound).looped());
    test.audio.stop(first);
    let second = test.audio.play(PlaySound::new(sound).looped());
    assert_ne!(first, second);
    test.run(1);
    assert_eq!(test.audio.state(first), SoundState::Stopped);
    assert_eq!(test.audio.state(second), SoundState::Playing);
}

#[test]
fn groups_are_found_by_name_and_keep_their_volume() {
    let mut audio = Audio::silent();
    assert!(audio.is_silent());
    let music = audio.add_group("music");
    let effects = audio.add_group("effects");
    assert_ne!(music, effects);
    assert_eq!(audio.add_group("music"), music);
    assert_eq!(audio.group("effects"), Some(effects));
    assert_eq!(audio.group("voices"), None);
    assert!((audio.volume(music) - 1.0).abs() < f32::EPSILON);
    audio.set_volume(music, 0.25);
    assert!((audio.volume(music) - 0.25).abs() < f32::EPSILON);
    assert!((audio.volume(effects) - 1.0).abs() < f32::EPSILON);
    audio.set_master_volume(0.0);
    assert!(audio.master_volume().abs() < f32::EPSILON);
}

#[test]
#[should_panic(expected = "a volume is finite and at least zero")]
fn a_negative_volume_is_refused() {
    let mut audio = Audio::silent();
    let music = audio.add_group("music");
    audio.set_volume(music, -1.0);
}

#[test]
fn a_sound_of_a_group_plays_and_stops() {
    let mut test = Test::new();
    let sound = test.sound();
    let effects = test.audio.add_group("effects");
    test.audio.set_volume(effects, 0.5);
    let id = test
        .audio
        .play(PlaySound::new(sound).in_group(effects).volume(0.5));
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Playing);
    test.run(frames_after(SOUND_DURATION));
    assert_eq!(test.audio.state(id), SoundState::Stopped);
}

#[test]
fn a_sound_placed_at_a_point_plays_and_stops() {
    let mut test = Test::new();
    let sound = test.sound();
    let listener = test.world.spawn((Position::new(WorldPos::ZERO),));
    test.audio.set_listener(Some(listener));
    assert_eq!(test.audio.listener(), Some(listener));
    let id = test.audio.play(
        PlaySound::new(sound)
            .at(WorldPos::new(3.0, -2.0, 0.0))
            .distances(1.0, 10.0),
    );
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Playing);
    test.run(frames_after(SOUND_DURATION));
    assert_eq!(test.audio.state(id), SoundState::Stopped);
}

#[test]
fn a_sound_on_an_entity_stops_once_the_entity_is_despawned() {
    let mut test = Test::new();
    let sound = test.sound();
    let car = test
        .world
        .spawn((Position::new(WorldPos::new(1.0, 1.0, 0.0)),));
    let id = test.audio.play(PlaySound::new(sound).looped().on(car));
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Playing);
    test.world.get_mut::<Position>(car).unwrap().current = WorldPos::new(5.0, 1.0, 0.0);
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Playing);
    test.world.despawn(car);
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Stopped);
}

#[test]
fn a_sound_on_an_entity_without_a_position_never_plays() {
    let mut test = Test::new();
    let sound = test.sound();
    let ghost = test.world.spawn(());
    let id = test.audio.play(PlaySound::new(sound).on(ghost));
    test.run(1);
    assert_eq!(test.audio.state(id), SoundState::Stopped);
}
