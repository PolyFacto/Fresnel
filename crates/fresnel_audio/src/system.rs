//! The audio in an app: its resources and its systems, in the presentation.

use fresnel_app::{App, FrameTime, Position};
use fresnel_assets::{
    Asset, Assets, Handle, VirtualFileSystem, VirtualPath, load_asset, update_assets,
};
use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, Res, ResMut, Resource, World};
use fresnel_script::{Presentation, register_library};

use crate::scripting::AUDIO_LIBRARY;
use crate::{Audio, Error, MixerSettings, Sound, StreamedSound, Voice};

/// The presentation stage of the audio's systems.
const AUDIO_STAGE: &str = "audio";
/// The system of [`AUDIO_STAGE`] hearing the voices placed in the world from the listener.
const PLACE_VOICES: &str = "audio.place_voices";
/// The longest time, in seconds, a placed voice moves over to where it is heard from: the frame's duration, so
/// that it moves smoothly until the next frame, but not longer after a frame that took long.
const MAX_PLACE_SECS: f32 = 0.1;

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
/// frame; until the settings load, the mixer has one bus, `Master`. Once per frame too, the sounds placed in the
/// world are heard from where the listener stands, and those following an entity from where it is drawn: call it
/// after adding the presentation's systems and scripts that play sounds and place the listener, so that its stage
/// runs after theirs and they are heard in the same frame.
///
/// The presentation's scripts play sounds through the `audio` library: `audio.play("sounds/hit.wav", { at = ball
/// })`.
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
    register_library::<Presentation>(world, &AUDIO_LIBRARY);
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
    let mut positions = Vec::new();
    schedule.add_exclusive_system(stage, PLACE_VOICES, move |world, _| {
        place_voices(world, &mut positions);
    });
    Ok(())
}

/// Where `entity` is drawn in this frame, between the two last ticks: where the sounds following it are heard
/// from. `None` if it has no `Position`.
pub(crate) fn drawn_position(world: &World, entity: Entity) -> Option<Vec3> {
    let position = world.get::<Position>(entity)?;
    Some(match world.resource::<FrameTime>() {
        Some(frame) => position.interpolated(frame.interpolation()),
        None => position.current,
    })
}

/// Hears the voices placed in the world from the listener, those following an entity from where it is drawn,
/// moving them over the frame's duration. `positions` is kept from one frame to the next, so that nothing is
/// allocated once it has grown.
fn place_voices(world: &mut World, positions: &mut Vec<(Voice, Vec3)>) {
    positions.clear();
    let Some(audio) = world.resource::<Audio>() else {
        return;
    };
    positions.extend(
        audio
            .followed()
            .filter_map(|(voice, entity)| drawn_position(world, entity).map(|at| (voice, at))),
    );
    let secs = world
        .resource::<FrameTime>()
        .map_or(0.0, |frame| frame.frame_secs().min(MAX_PLACE_SECS));
    if let Some(audio) = world.resource_mut::<Audio>() {
        audio.place(positions, secs);
    }
}

/// Adds the world's `Assets<T>` if it lacks them.
fn insert_assets<T: Asset>(world: &mut World) {
    if world.resource::<Assets<T>>().is_none() {
        world.insert_resource(Assets::<T>::new());
    }
}

/// Loads the asset of `path` from the world's file system, into its `Assets<T>`, added if it lacks them.
fn load<T: Asset>(world: &mut World, path: &VirtualPath) -> Handle<T> {
    load_asset(world, path).expect("add_audio adds a file system")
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

#[cfg(test)]
mod tests {
    use fresnel_app::Position;
    use fresnel_core::math::Vec3;
    use fresnel_ecs::World;

    use super::place_voices;
    use crate::test_support::{RATE, settled_frame, steady};
    use crate::{Audio, Place, PlaySettings, Sound};

    #[test]
    fn a_voice_following_an_entity_moves_with_it() {
        let (mut audio, mut output) = Audio::with_offline_output(RATE);
        let mut world = World::new();
        let entity = world.spawn((Position::new(Vec3::ZERO),));
        audio.play(
            &Sound::new(steady(0.5)),
            &PlaySettings {
                is_looping: true,
                place: Place::Following {
                    entity,
                    from: Vec3::ZERO,
                },
                ..PlaySettings::new("Master")
            },
        );
        world.insert_resource(audio);
        let mut positions = Vec::new();
        place_voices(&mut world, &mut positions);
        assert_eq!(settled_frame(&mut output), [0.5, 0.5]);
        // Along the listener's right, within its near distance: halfway to the right.
        world
            .get_mut::<Position>(entity)
            .expect("spawned with a position")
            .teleport(Vec3::new(1.0, 0.0, 0.0));
        place_voices(&mut world, &mut positions);
        let [left, right] = settled_frame(&mut output);
        assert!((left - 0.5 * 0.6).abs() < 1e-5, "{left}");
        assert!((right - 0.5).abs() < 1e-5, "{right}");
        // Despawned, it stays where the entity last stood.
        world.despawn(entity).expect("the entity exists");
        place_voices(&mut world, &mut positions);
        assert_eq!(settled_frame(&mut output), [left, right]);
    }
}
