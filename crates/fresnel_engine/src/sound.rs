//! The update of the audio, once per frame, after the frame schedule.

use fresnel_assets::Assets;
use fresnel_audio::Audio;
use fresnel_ecs::World;

use crate::Time;

/// Updates the [`Audio`] of `world` after the frame schedule: starts the sounds the systems
/// played once their assets are loaded, and moves the listener and the sounds that follow
/// entities to where the frame draws them.
///
/// # Panics
///
/// Panics if a system removed the `Audio`, the `Assets` or the `Time` of the engine.
pub(crate) fn update_audio(world: &mut World) {
    // Out of the world while it reads the world.
    let mut audio = world
        .remove_resource::<Audio>()
        .expect("the systems of the game do not remove the `Audio` of the engine");
    let time = *world
        .resource::<Time>()
        .expect("the systems of the game do not remove the `Time` of the engine");
    let assets = world
        .resource::<Assets>()
        .expect("the systems of the game do not remove the `Assets` of the engine");
    audio.update(world, assets, time.delta(), time.alpha());
    world.insert_resource(audio);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use fresnel_assets::{AssetConfig, LoadState};
    use fresnel_audio::{PlaySound, Sound, SoundLoader, SoundState};
    use fresnel_jobs::{JobConfig, JobSystem};
    use fresnel_math::WorldPos;
    use fresnel_spatial::Position;

    use super::*;

    /// Writes a silent mono 16-bit WAV file of 8000 samples per second lasting 100 ms.
    fn write_wav(path: &std::path::Path) {
        let data_size: u32 = 1_600;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_size).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        // PCM, one channel, 8000 samples and 16000 bytes per second, 2 bytes and 16 bits per
        // sample.
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&8_000_u32.to_le_bytes());
        bytes.extend_from_slice(&16_000_u32.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        bytes.resize(bytes.len() + 1_600, 0);
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn the_audio_plays_what_the_systems_asked_and_follows_the_entities() {
        let folder = tempfile::tempdir().unwrap();
        write_wav(&folder.path().join("step.wav"));
        let jobs = Arc::new(JobSystem::new(JobConfig::default()).unwrap());
        let mut assets = Assets::new(jobs, AssetConfig::new(folder.path())).unwrap();
        assets.register_loader(SoundLoader);
        let step = assets.load::<Sound>("step.wav");
        let start = Instant::now();
        while assets.state(step) == LoadState::Loading {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
            assets.update();
        }

        let mut world = World::new();
        let hero = world.spawn(Position::new(WorldPos::ZERO));
        let mut audio = Audio::silent();
        audio.set_listener(Some(hero));
        let id = audio.play(PlaySound::new(step).looped().on(hero));
        world.insert_resource(audio);
        world.insert_resource(assets);
        world.insert_resource(Time::new(Duration::from_millis(16), 0.5));

        update_audio(&mut world);
        let audio = world.resource::<Audio>().unwrap();
        assert_eq!(audio.state(id), SoundState::Playing);

        world.despawn(hero);
        update_audio(&mut world);
        let audio = world.resource::<Audio>().unwrap();
        assert_eq!(audio.state(id), SoundState::Stopped);
    }
}
