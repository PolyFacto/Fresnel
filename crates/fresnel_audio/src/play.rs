//! What a play of a sound asks for: which sound, in which group, how loud, how many times, and
//! where it is heard from.

use fresnel_assets::Handle;
use fresnel_ecs::Entity;
use fresnel_math::WorldPos;

use crate::Group;
use crate::sound::{Sound, StreamedSound};

/// The distance from the listener, in tiles, within which a sound placed in the world is heard at
/// its full volume, by default.
pub const DEFAULT_NEAR_DISTANCE: f32 = 2.0;

/// The distance from the listener, in tiles, beyond which a sound placed in the world is no
/// longer heard, by default.
pub const DEFAULT_FAR_DISTANCE: f32 = 30.0;

/// A sound to play, decoded at once or while it plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundSource {
    /// A [`Sound`], decoded when it loaded.
    Decoded(Handle<Sound>),
    /// A [`StreamedSound`], decoded while it plays.
    Streamed(Handle<StreamedSound>),
}

impl From<Handle<Sound>> for SoundSource {
    fn from(sound: Handle<Sound>) -> Self {
        Self::Decoded(sound)
    }
}

impl From<Handle<StreamedSound>> for SoundSource {
    fn from(sound: Handle<StreamedSound>) -> Self {
        Self::Streamed(sound)
    }
}

/// Where a sound is heard from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Place {
    /// Everywhere, the same in both ears, such as the music.
    Everywhere,
    /// A point of the world.
    At(WorldPos),
    /// The position of an entity, which it follows.
    On(Entity),
}

/// A play of a sound, given to [`Audio::play`](crate::Audio::play).
///
/// By default, the sound plays once, at its own volume, the same in both ears, outside of any
/// group. The methods change that:
///
/// ```
/// use fresnel_assets::Handle;
/// use fresnel_audio::{Audio, PlaySound, Sound};
/// use fresnel_math::WorldPos;
///
/// fn explode(audio: &mut Audio, boom: Handle<Sound>) {
///     let effects = audio.add_group("effects");
///     audio.play(
///         PlaySound::new(boom)
///             .in_group(effects)
///             .at(WorldPos::new(4.0, 2.0, 0.0))
///             .volume(0.8),
///     );
/// }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaySound {
    pub(crate) source: SoundSource,
    pub(crate) group: Option<Group>,
    pub(crate) looped: bool,
    pub(crate) volume: f32,
    pub(crate) place: Place,
    pub(crate) near: f32,
    pub(crate) far: f32,
}

impl PlaySound {
    /// A play of `sound`, once, at its own volume, the same in both ears, outside of any group.
    #[must_use]
    pub fn new(sound: impl Into<SoundSource>) -> Self {
        Self {
            source: sound.into(),
            group: None,
            looped: false,
            volume: 1.0,
            place: Place::Everywhere,
            near: DEFAULT_NEAR_DISTANCE,
            far: DEFAULT_FAR_DISTANCE,
        }
    }

    /// Plays the sound in `group`, whose volume it follows.
    #[must_use]
    pub fn in_group(mut self, group: Group) -> Self {
        self.group = Some(group);
        self
    }

    /// Plays the sound in a loop, until [`Audio::stop`](crate::Audio::stop) stops it.
    #[must_use]
    pub fn looped(mut self) -> Self {
        self.looped = true;
        self
    }

    /// Plays the sound at `volume` times its own volume: `0.0` is silent, `1.0` unchanged.
    ///
    /// # Panics
    ///
    /// Panics if `volume` is negative or not finite.
    #[must_use]
    pub fn volume(mut self, volume: f32) -> Self {
        crate::audio::check_volume(volume);
        self.volume = volume;
        self
    }

    /// Plays the sound at `position`, heard from the listener.
    #[must_use]
    pub fn at(mut self, position: WorldPos) -> Self {
        self.place = Place::At(position);
        self
    }

    /// Plays the sound at the [`Position`](fresnel_spatial::Position) of `entity`, which it
    /// follows as the entity moves, heard from the listener.
    ///
    /// The sound stops once the entity is despawned or loses its position. It does not start if
    /// the entity has none when the sound is loaded.
    #[must_use]
    pub fn on(mut self, entity: Entity) -> Self {
        self.place = Place::On(entity);
        self
    }

    /// Sets the distances from the listener, in tiles, between which a sound placed in the world
    /// fades: at full volume within `near`, silent beyond `far`. They are
    /// [`DEFAULT_NEAR_DISTANCE`] and [`DEFAULT_FAR_DISTANCE`] by default.
    ///
    /// # Panics
    ///
    /// Panics if `near` is negative, or if `far` is not finite or not greater than `near`.
    #[must_use]
    pub fn distances(mut self, near: f32, far: f32) -> Self {
        assert!(
            near >= 0.0 && far.is_finite() && far > near,
            "a sound fades between a near distance of at least zero and a farther finite one, \
             not between {near} and {far}"
        );
        self.near = near;
        self.far = far;
        self
    }
}
