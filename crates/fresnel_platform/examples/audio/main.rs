//! Audio demo: sounds and a looping music played on the mixer's buses, bus volumes changed while they play, a drone
//! whose pitch moves while it plays, and the voice limit cutting the least important sounds
//! (docs/architecture/audio.md).
//!
//! Run with `cargo run -p fresnel_platform --example audio --features dev,profiling`: F3 shows the audio's
//! counters (`audio.voices`, `audio.voices_cut`, `audio.mixer_load_permille`, `audio.late_buffers`), and the
//! content reloads while the demo runs. Every action is reported in the log.
//!
//! | Key | Does |
//! |---|---|
//! | 1 | A beep, on `SFX` |
//! | 2 | A noise burst, on `SFX`, at a random pitch |
//! | 3 | Fifty ticks at once, on `UI`, of random priorities: only 24 voices play (the mixer's `voice_limit`), the least important are cut |
//! | 4 | Starts the music (streamed, looping, fading in), or stops it (fading out) |
//! | 5 | Mutes or unmutes `Music` |
//! | 6 | Starts or stops the drone, on `Ambience`, its pitch slowly rising and falling |
//! | ↑ ↓ | The player's volume of `Music`, by tenths |
//! | ← → | The player's volume of `SFX`, by tenths |
//!
//! The keys are those of the top row and the arrows, on any keyboard layout.
//!
//! Try: unplugging the headphones while the music plays (the sound moves to the speakers within a second, the
//! music going on where it was), and plugging them back; changing a bus's volume while the music and the drone
//! play (no click); the burst (3) while the music plays: the music, of the highest priority, is never cut.
//!
//! **Content**: written at each start into `target/audio_demo/content` (the sounds are made by code). Edit
//! `audio/mixer.ron` while the demo runs: a bus's `volume`, or the `voice_limit` before a burst; or replace a sound
//! by a WAV or Ogg file of your own, under the same name.

mod sounds;
mod synth;

use std::error::Error;
use std::path::Path;

use fresnel_app::{App, AppSettings, FrameTime};
use fresnel_assets::{Assets, Handle, VirtualFileSystem, VirtualPath};
use fresnel_audio::{Audio, PlaySettings, Sound, StreamedSound, Voice};
use fresnel_core::Rng;
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;

/// Seed of the app and of the demo's random pitches and priorities.
const SEED: u64 = 0;
/// Where the demo writes its content.
const CONTENT_DIR: &str = "target/audio_demo/content";

const BEEP: ButtonAction = ButtonAction::new("demo.beep");
const NOISE: ButtonAction = ButtonAction::new("demo.noise");
const BURST: ButtonAction = ButtonAction::new("demo.burst");
const MUSIC: ButtonAction = ButtonAction::new("demo.music");
const MUTE_MUSIC: ButtonAction = ButtonAction::new("demo.mute_music");
const DRONE: ButtonAction = ButtonAction::new("demo.drone");
const MUSIC_LOUDER: ButtonAction = ButtonAction::new("demo.music_louder");
const MUSIC_QUIETER: ButtonAction = ButtonAction::new("demo.music_quieter");
const SFX_LOUDER: ButtonAction = ButtonAction::new("demo.sfx_louder");
const SFX_QUIETER: ButtonAction = ButtonAction::new("demo.sfx_quieter");

/// The demo's actions and their keys.
const KEYS: [(ButtonAction, KeyCode); 10] = [
    (BEEP, KeyCode::Digit1),
    (NOISE, KeyCode::Digit2),
    (BURST, KeyCode::Digit3),
    (MUSIC, KeyCode::Digit4),
    (MUTE_MUSIC, KeyCode::Digit5),
    (DRONE, KeyCode::Digit6),
    (MUSIC_LOUDER, KeyCode::ArrowUp),
    (MUSIC_QUIETER, KeyCode::ArrowDown),
    (SFX_LOUDER, KeyCode::ArrowRight),
    (SFX_QUIETER, KeyCode::ArrowLeft),
];

/// How many ticks the burst plays at once: twice the mixer's voice limit.
const BURST_TICKS: u32 = 50;
/// What the arrows change a bus's volume by.
const VOLUME_STEP: f32 = 0.1;
/// The loudest a bus's volume goes with the arrows: the game's balance, never louder.
const MAX_BUS_VOLUME: f32 = 1.0;
/// How long the music fades in and out, in seconds.
const MUSIC_FADE_SECS: f32 = 1.0;
/// How long the drone fades in and out, in seconds.
const DRONE_FADE_SECS: f32 = 0.5;
/// The range of the noise burst's random pitch.
const NOISE_PITCHES: std::ops::Range<f32> = 0.6..1.6;
/// How far the drone's pitch moves up and down: half an octave either way.
const DRONE_PITCH_DEPTH: f32 = 0.5;
/// How fast the drone's pitch rises and falls, in cycles per second.
const DRONE_PITCH_HZ: f32 = 0.2;
/// The music's priority: the highest, never cut.
const MUSIC_PRIORITY: u8 = 255;

/// The demo's sounds, and what plays.
struct Demo {
    beep: Handle<Sound>,
    noise: Handle<Sound>,
    tick: Handle<Sound>,
    drone: Handle<Sound>,
    music: Handle<StreamedSound>,
    music_voice: Option<Voice>,
    drone_voice: Option<Voice>,
    /// Seconds since the drone started, which its pitch follows.
    drone_secs: f32,
    random: Rng,
}

impl Resource for Demo {}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    sounds::write(Path::new(CONTENT_DIR))?;
    let mut content = VirtualFileSystem::new();
    content.mount_directory("demo", CONTENT_DIR)?;
    info!(
        "content in `{}`: edit it while the demo runs",
        std::path::absolute(CONTENT_DIR)?.display()
    );

    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    let mut bindings = Bindings::new();
    for (action, key) in KEYS {
        bindings.bind_button(action, ButtonInput::Key(key));
    }
    fresnel_input::add_actions(&mut app, bindings);
    app.world_mut().insert_resource(content);
    fresnel_audio::add_audio(&mut app, &VirtualPath::new(sounds::MIXER_PATH)?)?;
    let demo = load_sounds(&mut app)?;
    app.world_mut().insert_resource(demo);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.audio");
    schedule.add_system(world, stage, "demo.play", play);
    schedule.add_system(world, stage, "demo.drone", move_drone);

    info!(
        "1 beep, 2 noise, 3 burst, 4 music, 5 mute music, 6 drone; arrows: Music and SFX volumes"
    );
    fresnel_platform::run(&mut app, &jobs, WindowSettings::new("Fresnel audio demo"))?;
    Ok(())
}

/// Starts loading the demo's sounds.
fn load_sounds(app: &mut App) -> Result<Demo, Box<dyn Error>> {
    let world = app.world_mut();
    let files = world
        .remove_resource::<VirtualFileSystem>()
        .expect("the content is mounted");
    let sounds = world
        .resource_mut::<Assets<Sound>>()
        .expect("add_audio adds the sounds");
    let mut load = |path: &str| -> Result<Handle<Sound>, Box<dyn Error>> {
        Ok(sounds.load(&files, &VirtualPath::new(path)?))
    };
    let (beep, noise, tick, drone) = (
        load(sounds::BEEP_PATH)?,
        load(sounds::NOISE_PATH)?,
        load(sounds::TICK_PATH)?,
        load(sounds::DRONE_PATH)?,
    );
    let music = world
        .resource_mut::<Assets<StreamedSound>>()
        .expect("add_audio adds the streamed sounds")
        .load(&files, &VirtualPath::new(sounds::MUSIC_PATH)?);
    world.insert_resource(files);
    Ok(Demo {
        beep,
        noise,
        tick,
        drone,
        music,
        music_voice: None,
        drone_voice: None,
        drone_secs: 0.0,
        random: Rng::new(SEED, 0),
    })
}

/// Plays and stops what the keys ask for.
fn play(
    actions: Res<Actions>,
    mut audio: ResMut<Audio>,
    sounds: Res<Assets<Sound>>,
    streamed: Res<Assets<StreamedSound>>,
    mut demo: ResMut<Demo>,
) {
    let demo = &mut *demo;
    if actions.just_pressed(BEEP)
        && let Some(beep) = sounds.get(demo.beep)
    {
        audio.play(beep, &PlaySettings::new("SFX"));
    }
    if actions.just_pressed(NOISE)
        && let Some(noise) = sounds.get(demo.noise)
    {
        let pitch = demo.random.range_f32(NOISE_PITCHES);
        audio.play(
            noise,
            &PlaySettings {
                pitch,
                ..PlaySettings::new("SFX")
            },
        );
        info!("noise burst at pitch {pitch:.2}");
    }
    if actions.just_pressed(BURST)
        && let Some(tick) = sounds.get(demo.tick)
    {
        burst(&mut audio, tick, &mut demo.random);
    }
    if actions.just_pressed(MUSIC) {
        toggle_music(&mut audio, &streamed, demo);
    }
    if actions.just_pressed(DRONE) {
        toggle_drone(&mut audio, &sounds, demo);
    }
    change_buses(&actions, &mut audio);
}

/// Plays [`BURST_TICKS`] ticks at once, of random priorities.
fn burst(audio: &mut Audio, tick: &Sound, random: &mut Rng) {
    let mut refused = 0;
    for _ in 0..BURST_TICKS {
        let priority = random.below(u32::from(u8::MAX)) as u8;
        let pitch = random.range_f32(NOISE_PITCHES);
        let settings = PlaySettings {
            priority,
            pitch,
            ..PlaySettings::new("UI")
        };
        if audio.play(tick, &settings).is_none() {
            refused += 1;
        }
    }
    info!(
        "burst of {BURST_TICKS} ticks: {} voices play, {refused} ticks refused (every voice playing mattered more)",
        audio.playing_voices()
    );
}

fn toggle_music(audio: &mut Audio, streamed: &Assets<StreamedSound>, demo: &mut Demo) {
    match demo.music_voice.take() {
        Some(voice) if audio.is_playing(voice) => {
            audio.stop(voice, MUSIC_FADE_SECS);
            info!("music: fading out");
        }
        _ => {
            if let Some(music) = streamed.get(demo.music) {
                let settings = PlaySettings {
                    is_looping: true,
                    priority: MUSIC_PRIORITY,
                    fade_in_secs: MUSIC_FADE_SECS,
                    ..PlaySettings::new("Music")
                };
                demo.music_voice = audio.play_streamed(music, &settings);
                info!("music: fading in, streamed and looping");
            }
        }
    }
}

fn toggle_drone(audio: &mut Audio, sounds: &Assets<Sound>, demo: &mut Demo) {
    match demo.drone_voice.take() {
        Some(voice) if audio.is_playing(voice) => {
            audio.stop(voice, DRONE_FADE_SECS);
            info!("drone: fading out");
        }
        _ => {
            if let Some(drone) = sounds.get(demo.drone) {
                let settings = PlaySettings {
                    is_looping: true,
                    fade_in_secs: DRONE_FADE_SECS,
                    ..PlaySettings::new("Ambience")
                };
                demo.drone_voice = audio.play(drone, &settings);
                demo.drone_secs = 0.0;
                info!("drone: fading in, its pitch slowly rising and falling");
            }
        }
    }
}

/// Moves the drone's pitch, every frame, while it plays.
fn move_drone(time: Res<FrameTime>, mut audio: ResMut<Audio>, mut demo: ResMut<Demo>) {
    let Some(voice) = demo.drone_voice else {
        return;
    };
    demo.drone_secs += time.frame_secs();
    let wave = (demo.drone_secs * DRONE_PITCH_HZ * std::f32::consts::TAU).sin();
    audio.set_pitch(
        voice,
        2.0_f32.powf(wave * DRONE_PITCH_DEPTH),
        time.frame_secs(),
    );
}

/// Changes the player's volumes of `Music` and `SFX`, and mutes `Music`, as the keys ask.
fn change_buses(actions: &Actions, audio: &mut Audio) {
    for (bus, louder, quieter) in [
        ("Music", MUSIC_LOUDER, MUSIC_QUIETER),
        ("SFX", SFX_LOUDER, SFX_QUIETER),
    ] {
        let step = if actions.just_pressed(louder) {
            VOLUME_STEP
        } else if actions.just_pressed(quieter) {
            -VOLUME_STEP
        } else {
            continue;
        };
        let volume = audio.bus_volume(bus).unwrap_or(1.0);
        let volume = ((volume + step) / VOLUME_STEP).round() * VOLUME_STEP;
        audio.set_bus_volume(bus, volume.clamp(0.0, MAX_BUS_VOLUME));
        info!(
            "{bus} volume: {:.0} %",
            audio.bus_volume(bus).unwrap_or(0.0) * 100.0
        );
    }
    if actions.just_pressed(MUTE_MUSIC) {
        let is_muted = !audio.is_bus_muted("Music").unwrap_or(false);
        audio.set_bus_muted("Music", is_muted);
        info!("Music {}", if is_muted { "muted" } else { "unmuted" });
    }
}
