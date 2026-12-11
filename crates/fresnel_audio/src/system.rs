//! The audio in an app: its resources and its systems, in the presentation.

use fresnel_app::App;
use fresnel_assets::{Asset, Assets, Handle, VirtualFileSystem, VirtualPath, update_assets};
use fresnel_ecs::{Res, ResMut, Resource, World};

use crate::{Audio, Error, MixerSettings, Sound, StreamedSound};

/// The presentation stage of the audio's systems.
const AUDIO_STAGE: &str = "audio";

/// The mixer's settings file, and how many of its reloads were applied.
struct MixerFile {
    handle: Handle<MixerSettings>,
    /// Whether its first version was applied.
    is_applied: bool,
    reloads_seen: usize,
}

impl Resource for MixerFile {}

/// Adds the audio to `app`'s presentation: an [`Audio`] resource playing through the system's default device,
/// the mixer's settings read from `settings` ([`MixerSettings`], `audio/mixer.ron` by convention) in the app's
/// `VirtualFileSystem` (added if it lacks one), and the [`Assets`] of [`Sound`] and [`StreamedSound`] that the
/// game loads its sounds into. Sounds and settings are loaded, and reloaded when their files change, once per
/// frame; until the settings load, the mixer has one bus, `Master`.
///
/// The simulation never sees the audio: a headless run does not call this. Calling it again does nothing.
///
/// # Errors
///
/// [`Error::Thread`] if the system cannot start the thread that drives the device.
pub fn add_audio(app: &mut App, settings: &VirtualPath) -> Result<(), Error> {
    if app.world().resource::<Audio>().is_some() {
        return Ok(());
    }
    let audio = Audio::new()?;
    let world = app.world_mut();
    if world.resource::<VirtualFileSystem>().is_none() {
        world.insert_resource(VirtualFileSystem::new());
    }
    let file = MixerFile {
        handle: load(world, settings),
        is_applied: false,
        reloads_seen: 0,
    };
    insert_assets::<Sound>(world);
    insert_assets::<StreamedSound>(world);
    world.insert_resource(file);
    world.insert_resource(audio);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage(AUDIO_STAGE);
    schedule.add_system(world, stage, "audio.sounds", update_assets::<Sound>);
    schedule.add_system(
        world,
        stage,
        "audio.streamed_sounds",
        update_assets::<StreamedSound>,
    );
    schedule.add_system(
        world,
        stage,
        "audio.mixer_file",
        update_assets::<MixerSettings>,
    );
    schedule.add_system(world, stage, "audio.update", update_audio);
    Ok(())
}

/// Adds the world's `Assets<T>` if it lacks them.
fn insert_assets<T: Asset>(world: &mut World) {
    if world.resource::<Assets<T>>().is_none() {
        world.insert_resource(Assets::<T>::new());
    }
}

/// Loads the asset of `path` from the world's file system, into its `Assets<T>`, added if it lacks them.
fn load<T: Asset>(world: &mut World, path: &VirtualPath) -> Handle<T> {
    let mut assets = world.remove_resource::<Assets<T>>().unwrap_or_default();
    let files = world
        .resource::<VirtualFileSystem>()
        .expect("add_audio adds a file system");
    let handle = assets.load(files, path);
    world.insert_resource(assets);
    handle
}

/// Applies the mixer's settings when they load or reload, then catches up with the audio thread.
fn update_audio(
    mut audio: ResMut<Audio>,
    mut file: ResMut<MixerFile>,
    settings: Res<Assets<MixerSettings>>,
) {
    let reloaded = settings.reloaded();
    let is_changed = reloaded[file.reloads_seen..].contains(&file.handle);
    file.reloads_seen = reloaded.len();
    if let Some(loaded) = settings.get(file.handle)
        && (!file.is_applied || is_changed)
    {
        file.is_applied = true;
        if let Err(problem) = audio.apply_settings(loaded) {
            fresnel_core::error!("the mixer's settings cannot be used: {problem}");
        }
    }
    audio.update();
}
