//! Audio of the Fresnel engine: the output device, an in-house mixer whose buses the game defines as data, voices
//! played, changed and faded while they play, and sounds read from the game's content (ADR 0062).
//!
//! ```no_run
//! use fresnel_app::{App, AppSettings};
//! use fresnel_assets::{Assets, VirtualFileSystem, VirtualPath};
//! use fresnel_audio::{Audio, PlaySettings, Sound};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut app = App::new(AppSettings::new(42));
//! let mut content = VirtualFileSystem::new();
//! content.mount_directory("base", "content")?;
//! app.world_mut().insert_resource(content);
//! fresnel_audio::add_audio(&mut app, &VirtualPath::new("audio/mixer.ron")?)?;
//!
//! // In a system of the presentation, once the sound is loaded:
//! fn ring(audio: &mut Audio, sounds: &Assets<Sound>, bell: fresnel_assets::Handle<Sound>) {
//!     if let Some(bell) = sounds.get(bell) {
//!         audio.play(bell, &PlaySettings { volume: 0.8, ..PlaySettings::new("SFX") });
//!     }
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # Threads
//!
//! The game asks [`Audio`] to play, change and stop sounds; it sends commands through a lock-free queue to the
//! audio thread, which the device calls for each of its buffers. That thread mixes the voices into their buses
//! and the buses into the output: it never allocates, never frees memory and never waits for the game, so a
//! frame of the game taking long never breaks the sound. A third thread opens the device, opens it again when
//! it is lost or the default device changes (headphones plugged in or out), and decodes streamed music ahead
//! of its voice. Without a device, the mix is computed silently, and sounds end on time.
//!
//! # Sounds
//!
//! A [`Sound`] is decoded when it loads (WAV or Ogg Vorbis): what most sounds are. A [`StreamedSound`] (Ogg
//! Vorbis) is decoded while it plays: long music. Both reload when their file changes; voices already playing
//! finish with the version they started with.
//!
//! # Features
//!
//! None of its own: its counters (`audio.voices`, `audio.mixer_load_permille`, `audio.voices_cut`, ...) are
//! reported when `fresnel_core`'s `profiling` is on, and its files reload when `fresnel_assets`' `dev` is.
//!
//! Design notes: `docs/architecture/audio.md`.

mod audio;
mod bus_layout;
mod bus_mix;
mod buses;
mod command;
mod device;
mod error;
mod interpolation;
mod keeper;
mod mix_report;
mod mixer;
mod mixer_settings;
mod offline;
mod output;
mod playback;
mod queue;
mod ramp;
mod scripting;
mod shared;
mod sound;
mod source;
mod spatial;
mod streamed_sound;
mod streaming;
mod sync;
mod system;
#[cfg(test)]
mod test_support;
mod voices;
mod vorbis;
mod wav;

pub use audio::{Audio, DEFAULT_PRIORITY, MAX_PITCH, MIN_PITCH, PlaySettings};
pub use error::Error;
pub use mixer_settings::{BusSettings, MAX_VOICE_LIMIT, MixerProblem, MixerSettings};
pub use offline::OfflineOutput;
pub use sound::{Channels, Sound, SoundData, SoundProblem};
pub use spatial::{Attenuation, Listener, Place};
pub use streamed_sound::StreamedSound;
pub use system::add_audio;
pub use voices::Voice;
pub use wav::encode_wav;
