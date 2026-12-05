//! Audio of the Fresnel engine: sounds played once or in a loop, mixed in groups, and placed in
//! the world, built on [kira](https://crates.io/crates/kira).
//!
//! - A [`Sound`] is an asset decoded when it loads, for the effects, and a [`StreamedSound`] one
//!   decoded while it plays, for the music and the ambiences. The [`SoundLoader`] and the
//!   [`StreamedSoundLoader`] read them from WAV, Ogg Vorbis and FLAC files.
//! - [`Audio`] is the resource that plays them, as a [`PlaySound`] describes it: once or in a
//!   loop, in a [`Group`] of the game under a volume of its own, the same in both ears or placed
//!   in the world, at a point or on an entity it follows, heard from the listener entity.
//! - [`Audio::update`] starts the sounds whose asset is loaded and moves the listener and the
//!   sounds that follow entities: the engine calls it once per frame.
//!
//! Without an audio device, the audio is silent: the game runs, and its sounds advance at the
//! pace of the game. The tests use that output.
//!
//! How to play sounds from engine and game code is described in
//! `docs/engine/procedures/audio.md`.
//!
//! # Examples
//!
//! ```no_run
//! use std::sync::Arc;
//! use std::time::Duration;
//!
//! use fresnel_assets::{AssetConfig, Assets};
//! use fresnel_audio::{Audio, AudioConfig, PlaySound, SoundLoader, StreamedSound,
//!     StreamedSoundLoader};
//! use fresnel_ecs::World;
//! use fresnel_jobs::{JobConfig, JobSystem};
//!
//! let jobs = Arc::new(JobSystem::new(JobConfig::default())?);
//! let mut assets = Assets::new(jobs, AssetConfig::new("assets"))?;
//! assets.register_loader(SoundLoader);
//! assets.register_loader(StreamedSoundLoader);
//!
//! let mut audio = Audio::new(AudioConfig::default());
//! let music = audio.add_group("music");
//! audio.set_volume(music, 0.6);
//! let theme = assets.load::<StreamedSound>("music/theme.ogg");
//! let playing = audio.play(PlaySound::new(theme).in_group(music).looped());
//!
//! // Each frame:
//! let world = World::new();
//! assets.update();
//! audio.update(&world, &assets, Duration::from_millis(16), 1.0);
//!
//! // Later:
//! audio.stop(playing);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod audio;
mod output;
mod play;
mod sound;

pub use crate::audio::{
    Audio, AudioConfig, AudioOutput, Group, LISTENER_HEIGHT, SoundId, SoundState,
};
pub use crate::play::{DEFAULT_FAR_DISTANCE, DEFAULT_NEAR_DISTANCE, PlaySound, SoundSource};
pub use crate::sound::{
    SOUND_EXTENSIONS, Sound, SoundError, SoundLoader, StreamedSound, StreamedSoundLoader,
};
