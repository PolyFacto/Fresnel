//! The audio of a game: the resource that plays the sounds, mixes them in groups, and places them
//! in the world.

use std::time::Duration;

use fresnel_assets::{Assets, LoadState};
use fresnel_ecs::{Entity, Resource, World};
use fresnel_math::glam::{Mat3, Quat};
use fresnel_math::{Vec3, WorldPos};
use fresnel_spatial::Position;
use kira::listener::ListenerHandle;
use kira::sound::FromFileError;
use kira::sound::static_sound::StaticSoundHandle;
use kira::sound::streaming::StreamingSoundHandle;
use kira::sound::{PlaybackState, SoundData};
use kira::track::{SpatialTrackBuilder, SpatialTrackHandle, TrackHandle};
use kira::{Decibels, Tween};

use crate::output::Output;
use crate::play::{Place, PlaySound, SoundSource};

/// The amplitude below which a volume is silent: the one of the silence of kira, -60 dB.
const SILENT_AMPLITUDE: f32 = 0.001;

/// The factor from the base-10 logarithm of an amplitude to decibels.
const DECIBELS_PER_DECADE: f32 = 20.0;

/// How high above its entity the listener hears from, in tiles, looking down at the ground.
///
/// kira gives each ear of the listener the sounds in front of it, and few of those behind it.
/// Heard from the ground, a sound on the listener's entity would be behind both ears, and a
/// sound down the screen behind the listener: both much quieter. Heard from above, looking down
/// like the camera, the sounds of the ground are in front of the listener. The height stays
/// below the near distance by default, so that the sounds of its entity keep their full volume.
pub const LISTENER_HEIGHT: f32 = 1.0;

/// How the audio of a game is set up, given to [`Audio::new`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioConfig {
    /// Where the mix goes.
    pub output: AudioOutput,
}

/// Where the mix of the [`Audio`] goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioOutput {
    /// The default audio device of the system, or nowhere if it cannot be opened.
    #[default]
    Device,
    /// Nowhere: the sounds advance at the pace of the game, without a device.
    Silent,
}

/// A group of sounds mixed together, under a volume of their own, such as the music or the
/// effects. It is created by [`Audio::add_group`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Group(u32);

/// A sound played by [`Audio::play`], to stop it or to know whether it still plays.
///
/// Once the sound is over, the identifier stays stopped: it never names another play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SoundId {
    index: u32,
    generation: u32,
}

/// Whether a sound played by [`Audio::play`] is heard, given by [`Audio::state`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoundState {
    /// The sound starts once its asset is loaded.
    Loading,
    /// The sound is heard.
    Playing,
    /// The sound is over, was stopped, or could not play.
    Stopped,
}

/// The audio of a game: plays sounds once or in a loop, mixes them in groups, and places them in
/// the world.
///
/// It is a resource of the world, which the systems of the frame schedule play sounds from:
///
/// 1. [`Audio::add_group`] creates the groups of the game, such as the music and the effects,
///    each under a volume of its own, all under a master volume.
/// 2. [`Audio::play`] plays a [`Sound`](crate::Sound) or a [`StreamedSound`](crate::StreamedSound)
///    as a [`PlaySound`] describes it, and returns its [`SoundId`]. [`Audio::stop`] stops it.
/// 3. [`Audio::set_listener`] sets the entity the sounds placed in the world are heard from.
/// 4. [`Audio::update`], once per frame, starts the sounds whose assets are loaded and moves the
///    listener and the sounds that follow entities.
///
/// The simulation never plays sounds: a dedicated server has no audio, and the ticks a client
/// predicts may run again.
///
/// The sounds are placed in the world as the screen shows it: the left and the right ears hear
/// the left and the right of the screen.
pub struct Audio {
    output: Output,
    listener: ListenerHandle,
    listener_entity: Option<Entity>,
    master_volume: f32,
    /// The track of the sounds outside of any group.
    ungrouped: TrackHandle,
    groups: Vec<GroupTrack>,
    slots: Vec<Slot>,
    /// The indices of the slots that hold no sound.
    free: Vec<u32>,
}

impl Resource for Audio {}

/// The track of a group.
struct GroupTrack {
    name: String,
    track: TrackHandle,
    volume: f32,
}

/// A play of a sound, or the place of one.
struct Slot {
    /// Increased each time the slot is freed, so that the identifiers of its past sounds stay
    /// stopped.
    generation: u32,
    sound: Option<Active>,
}

/// A sound waiting for its asset, or playing.
enum Active {
    Loading(PlaySound),
    /// Boxed: the handles of kira are far larger than a play waiting for its asset.
    Playing(Box<Playing>),
}

/// A sound that plays.
struct Playing {
    handle: PlayingHandle,
    /// The track that places the sound in the world, if it is placed.
    track: Option<SpatialTrackHandle>,
    /// The entity the sound follows, if it follows one.
    follows: Option<Entity>,
}

/// The handle of kira on a sound that plays.
enum PlayingHandle {
    Decoded(StaticSoundHandle),
    Streamed(StreamingSoundHandle<FromFileError>),
}

impl PlayingHandle {
    fn state(&self) -> PlaybackState {
        match self {
            Self::Decoded(handle) => handle.state(),
            Self::Streamed(handle) => handle.state(),
        }
    }

    fn stop(&mut self) {
        match self {
            Self::Decoded(handle) => handle.stop(Tween::default()),
            Self::Streamed(handle) => handle.stop(Tween::default()),
        }
    }
}

impl Audio {
    /// The audio of a game, mixed for the output `config` gives.
    ///
    /// When the audio device cannot be opened, the error is logged and the audio is silent: the
    /// game still runs, and its sounds still advance.
    #[must_use]
    pub fn new(config: AudioConfig) -> Self {
        let mut output = match config.output {
            AudioOutput::Device => Output::device(),
            AudioOutput::Silent => Output::silent(),
        };
        let listener = output.add_listener(listening_point(WorldPos::ZERO), listener_orientation());
        let ungrouped = output.add_track();
        Self {
            output,
            listener,
            listener_entity: None,
            master_volume: 1.0,
            ungrouped,
            groups: Vec::new(),
            slots: Vec::new(),
            free: Vec::new(),
        }
    }

    /// The audio of a game without a device: the sounds advance at the pace of the game, and are
    /// never heard.
    #[must_use]
    pub fn silent() -> Self {
        Self::new(AudioConfig {
            output: AudioOutput::Silent,
        })
    }

    /// Whether the mix is dropped instead of played on a device: the output asked for is silent,
    /// or the device could not be opened.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.output.is_silent()
    }

    /// Creates the group `name`, at full volume, or returns it if it exists.
    ///
    /// # Panics
    ///
    /// Panics if the mixer holds as many groups as it can: 127.
    pub fn add_group(&mut self, name: &str) -> Group {
        if let Some(group) = self.group(name) {
            return group;
        }
        let index = u32::try_from(self.groups.len())
            .expect("the mixer holds far fewer groups than `u32::MAX`");
        let track = self.output.add_track();
        self.groups.push(GroupTrack {
            name: name.to_owned(),
            track,
            volume: 1.0,
        });
        Group(index)
    }

    /// The group `name`, if [`Audio::add_group`] created it.
    #[must_use]
    pub fn group(&self, name: &str) -> Option<Group> {
        let index = self.groups.iter().position(|group| group.name == name)?;
        // `add_group` checked that the number of groups fits in a `u32`.
        u32::try_from(index).ok().map(Group)
    }

    /// The volume of `group`: `0.0` is silent, `1.0` unchanged.
    ///
    /// # Panics
    ///
    /// Panics if `group` was not created by this audio.
    #[must_use]
    pub fn volume(&self, group: Group) -> f32 {
        self.group_track(group).volume
    }

    /// Sets the volume of `group`, which every sound of the group follows at once: `0.0` is
    /// silent, `1.0` unchanged.
    ///
    /// # Panics
    ///
    /// Panics if `volume` is negative or not finite, or if `group` was not created by this
    /// audio.
    pub fn set_volume(&mut self, group: Group, volume: f32) {
        check_volume(volume);
        let group = &mut self.groups[group_index(group)];
        group.volume = volume;
        group.track.set_volume(decibels(volume), Tween::default());
    }

    /// The master volume, which every sound follows: `0.0` is silent, `1.0` unchanged.
    #[must_use]
    pub fn master_volume(&self) -> f32 {
        self.master_volume
    }

    /// Sets the master volume, which every sound follows at once: `0.0` is silent, `1.0`
    /// unchanged.
    ///
    /// # Panics
    ///
    /// Panics if `volume` is negative or not finite.
    pub fn set_master_volume(&mut self, volume: f32) {
        check_volume(volume);
        self.master_volume = volume;
        self.output.set_main_volume(decibels(volume));
    }

    /// The entity the sounds placed in the world are heard from, if it is set.
    #[must_use]
    pub fn listener(&self) -> Option<Entity> {
        self.listener_entity
    }

    /// Sets the entity the sounds placed in the world are heard from, such as the character of
    /// the player or the camera. [`Audio::update`] moves the listener to its
    /// [`Position`]; while it is not set, or has no position, the listener stays where it was
    /// last, from the origin of the world at first.
    pub fn set_listener(&mut self, entity: Option<Entity>) {
        self.listener_entity = entity;
    }

    /// Plays a sound as `play` describes it, and returns its identifier.
    ///
    /// The sound starts at the next [`Audio::update`] once its asset is loaded. It does not play
    /// if its asset fails to load, if it follows an entity that has no position by then, or if
    /// the mixer already plays as many sounds as it can: a warning is logged.
    ///
    /// # Panics
    ///
    /// Panics if the group of `play` was not created by this audio.
    pub fn play(&mut self, play: PlaySound) -> SoundId {
        if let Some(group) = play.group {
            assert!(
                group_index(group) < self.groups.len(),
                "the group of a sound is created by the audio that plays it"
            );
        }
        let index = if let Some(index) = self.free.pop() {
            index
        } else {
            let index = u32::try_from(self.slots.len())
                .expect("fewer than `u32::MAX` sounds play at the same time");
            self.slots.push(Slot {
                generation: 0,
                sound: None,
            });
            index
        };
        let slot = &mut self.slots[slot_index(index)];
        slot.sound = Some(Active::Loading(play));
        SoundId {
            index,
            generation: slot.generation,
        }
    }

    /// Stops the sound `id`, after a short fade that avoids a click. Does nothing if it is
    /// already stopped.
    pub fn stop(&mut self, id: SoundId) {
        if let Some(Active::Playing(playing)) = self.take(id) {
            stop(playing);
        }
    }

    /// Whether the sound `id` is loading, playing or stopped.
    ///
    /// A sound played once stops at the [`Audio::update`] that follows its end.
    #[must_use]
    pub fn state(&self, id: SoundId) -> SoundState {
        match self.active(id) {
            Some(Active::Loading(_)) => SoundState::Loading,
            Some(Active::Playing(_)) => SoundState::Playing,
            None => SoundState::Stopped,
        }
    }

    /// Updates the audio after a frame, `elapsed` after the previous one, with `alpha` the
    /// fraction of a tick elapsed since the last one, which places the entities between their
    /// two last positions as the frame draws them.
    ///
    /// It moves the listener and the sounds that follow entities to the [`Position`] of their
    /// entity in `world`, stops the sounds whose entity is gone, starts the sounds whose asset is
    /// loaded in `assets`, and forgets the sounds that are over. The silent output mixes the
    /// time `elapsed`, so that its sounds advance as on a device.
    pub fn update(&mut self, world: &World, assets: &Assets, elapsed: Duration, alpha: f32) {
        fresnel_profile::zone!("audio update");
        let position_of = |entity: Entity| {
            world
                .get::<Position>(entity)
                .map(|position| position.interpolate(alpha))
        };
        if let Some(position) = self.listener_entity.and_then(position_of) {
            self.listener
                .set_position(listening_point(position), Tween::default());
        }
        for index in 0..self.slots.len() {
            let Some(active) = self.slots[index].sound.take() else {
                continue;
            };
            let next = match active {
                Active::Loading(play) => self.start(play, assets, position_of),
                Active::Playing(playing) => follow(playing, position_of),
            };
            if next.is_none() {
                self.release(index);
            }
            self.slots[index].sound = next;
        }
        self.output.advance(elapsed);
        for index in 0..self.slots.len() {
            let slot = &mut self.slots[index];
            if let Some(Active::Playing(playing)) = &slot.sound
                && playing.handle.state() == PlaybackState::Stopped
            {
                slot.sound = None;
                self.release(index);
            }
        }
    }

    /// Starts `play` if its asset is loaded, and returns what its slot holds next.
    fn start(
        &mut self,
        play: PlaySound,
        assets: &Assets,
        position_of: impl Fn(Entity) -> Option<WorldPos>,
    ) -> Option<Active> {
        let state = match play.source {
            SoundSource::Decoded(sound) => assets.state(sound),
            SoundSource::Streamed(sound) => assets.state(sound),
        };
        match state {
            LoadState::Loading => return Some(Active::Loading(play)),
            // `Assets` logs why the load failed.
            LoadState::Failed => return None,
            LoadState::Loaded => {}
        }
        let position = match play.place {
            Place::Everywhere => None,
            Place::At(position) => Some(position),
            Place::On(entity) => {
                let Some(position) = position_of(entity) else {
                    fresnel_log::warn!(
                        "a sound on the entity {entity:?} does not play: the entity has no \
                         position"
                    );
                    return None;
                };
                Some(position)
            }
        };
        let listener = self.listener.id();
        let group = match play.group {
            Some(group) => &mut self.groups[group_index(group)].track,
            None => &mut self.ungrouped,
        };
        let mut track = match position {
            Some(position) => {
                let builder = SpatialTrackBuilder::new()
                    .distances((play.near, play.far))
                    .persist_until_sounds_finish(true);
                match group.add_spatial_sub_track(listener, to_mint(audio_space(position)), builder)
                {
                    Ok(track) => Some(track),
                    Err(error) => {
                        fresnel_log::warn!("a sound placed in the world cannot play: {error}");
                        return None;
                    }
                }
            }
            None => None,
        };
        let volume = decibels(play.volume);
        let handle = match play.source {
            SoundSource::Decoded(sound) => {
                let sound = assets.get(sound)?;
                let mut data = sound.data().volume(volume);
                if play.looped {
                    data = data.loop_region(..);
                }
                play_on(data, track.as_mut(), group).map(PlayingHandle::Decoded)
            }
            SoundSource::Streamed(sound) => {
                let sound = assets.get(sound)?;
                let mut data = match sound.decoder() {
                    Ok(data) => data.volume(volume),
                    Err(error) => {
                        fresnel_log::warn!("a streamed sound cannot play: {error}");
                        return None;
                    }
                };
                if play.looped {
                    data = data.loop_region(..);
                }
                play_on(data, track.as_mut(), group).map(PlayingHandle::Streamed)
            }
        };
        match handle {
            Ok(handle) => Some(Active::Playing(Box::new(Playing {
                handle,
                track,
                follows: match play.place {
                    Place::On(entity) => Some(entity),
                    Place::Everywhere | Place::At(_) => None,
                },
            }))),
            Err(error) => {
                fresnel_log::warn!("a sound cannot play: {error}");
                None
            }
        }
    }

    /// The group track of `group`.
    fn group_track(&self, group: Group) -> &GroupTrack {
        &self.groups[group_index(group)]
    }

    /// The sound `id`, if it is loading or playing.
    fn active(&self, id: SoundId) -> Option<&Active> {
        let slot = self.slots.get(slot_index(id.index))?;
        if slot.generation == id.generation {
            slot.sound.as_ref()
        } else {
            None
        }
    }

    /// Takes the sound `id` out of its slot, and frees the slot.
    fn take(&mut self, id: SoundId) -> Option<Active> {
        let slot = self.slots.get_mut(slot_index(id.index))?;
        if slot.generation != id.generation {
            return None;
        }
        let active = slot.sound.take()?;
        self.release(slot_index(id.index));
        Some(active)
    }

    /// Frees the slot `index`, whose sound is over: the identifier of the sound stays stopped.
    fn release(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        slot.generation = slot.generation.wrapping_add(1);
        // Slots are only made by `play`, whose index is a `u32`.
        self.free
            .push(u32::try_from(index).expect("the index of a slot fits in a `u32`"));
    }
}

/// Moves `playing` to the position of the entity it follows, or stops it if the entity has none,
/// and returns what its slot holds next.
fn follow(
    mut playing: Box<Playing>,
    position_of: impl Fn(Entity) -> Option<WorldPos>,
) -> Option<Active> {
    let Some(entity) = playing.follows else {
        return Some(Active::Playing(playing));
    };
    // A sound that follows an entity is always placed in the world, on a track of its own.
    if let (Some(position), Some(track)) = (position_of(entity), &mut playing.track) {
        track.set_position(to_mint(audio_space(position)), Tween::default());
        Some(Active::Playing(playing))
    } else {
        stop(playing);
        None
    }
}

/// Plays `data` on the track that places it in the world if it has one, or else on the track of
/// its group. The error says why it cannot play.
fn play_on<D: SoundData>(
    data: D,
    spatial: Option<&mut SpatialTrackHandle>,
    group: &mut TrackHandle,
) -> Result<D::Handle, String> {
    let played = match spatial {
        Some(track) => track.play(data),
        None => group.play(data),
    };
    played.map_err(|error| error.to_string())
}

/// Stops a sound that plays. Its track lives until the end of the fade.
fn stop(mut playing: Box<Playing>) {
    playing.handle.stop();
}

/// Panics if `volume` is not a volume: negative or not finite.
pub(crate) fn check_volume(volume: f32) {
    assert!(
        volume.is_finite() && volume >= 0.0,
        "a volume is finite and at least zero, not {volume}"
    );
}

/// A volume, `1.0` unchanged, in decibels.
fn decibels(volume: f32) -> Decibels {
    if volume <= SILENT_AMPLITUDE {
        Decibels::SILENCE
    } else {
        Decibels(DECIBELS_PER_DECADE * volume.log10())
    }
}

/// The index of `group` in the groups of the audio.
fn group_index(group: Group) -> usize {
    // A `u32` always fits in a `usize` on the targets of the engine.
    group.0 as usize
}

/// The index of a slot, from the index of a sound.
fn slot_index(index: u32) -> usize {
    index as usize
}

/// A world position in the space kira places the sounds in.
///
/// The world, as the screen shows it, is a mirror image of a right-handed space: going from `+x`
/// to `+y` turns clockwise on the screen. kira takes a right-handed space, so `x` and `y` are
/// swapped, which makes the left and the right of the listener those of the screen.
fn audio_space(position: WorldPos) -> Vec3 {
    let Vec3 { x, y, z } = position.0;
    Vec3::new(y, x, z)
}

/// A vector of glam as kira takes it.
fn to_mint(vector: Vec3) -> mint::Vector3<f32> {
    mint::Vector3 {
        x: vector.x,
        y: vector.y,
        z: vector.z,
    }
}

/// Where the listener of an entity at `position` hears from, in the space of kira:
/// [`LISTENER_HEIGHT`] above it.
fn listening_point(position: WorldPos) -> mint::Vector3<f32> {
    to_mint(audio_space(position + Vec3::Z * LISTENER_HEIGHT))
}

/// The orientation of the listener in the space of kira: looking down at the ground, its right
/// ear towards the right of the screen, and the top of its head towards the top of the screen.
///
/// kira puts the right ear of the listener on its `+x` axis, the top of its head on `+y`, and
/// its face towards `-z`.
fn listener_orientation() -> mint::Quaternion<f32> {
    let right = audio_space(WorldPos::new(1.0, -1.0, 0.0)).normalize();
    let head = audio_space(WorldPos::new(-1.0, -1.0, 0.0)).normalize();
    let back = right.cross(head);
    let rotation = Quat::from_mat3(&Mat3::from_cols(right, head, back));
    mint::Quaternion {
        v: to_mint(rotation.xyz()),
        s: rotation.w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Turns the vector of kira `vector` by the orientation of the listener.
    fn listener_axis(vector: Vec3) -> Vec3 {
        let mint::Quaternion { v, s } = listener_orientation();
        Quat::from_xyzw(v.x, v.y, v.z, s) * vector
    }

    /// The gains of the left and the right ears for a sound at `sound`, heard by the listener of
    /// an entity at `entity`, as kira 0.12 computes them with its default spatialisation
    /// strength: each ear is 0.1 from the head, turned 22.5° forward, and hears
    /// `0.25 + 0.75 × (1 + cos θ) / 2`, θ the angle between the ear and the sound.
    fn ear_gains(entity: WorldPos, sound: WorldPos) -> (f32, f32) {
        const EAR_DISTANCE: f32 = 0.1;
        const STRENGTH: f32 = 0.75;
        let head = Vec3::from(listening_point(entity));
        let sound = audio_space(sound);
        let gain = |side: f32| {
            let ear = head + listener_axis(Vec3::X * side * EAR_DISTANCE);
            let facing = listener_axis(
                Quat::from_rotation_y(side * std::f32::consts::FRAC_PI_8) * Vec3::X * side,
            );
            let towards_sound = (sound - ear).normalize_or_zero();
            1.0 - STRENGTH + STRENGTH * (facing.dot(towards_sound) + 1.0) / 2.0
        };
        (gain(-1.0), gain(1.0))
    }

    #[test]
    fn the_right_ear_of_the_listener_hears_the_right_of_the_screen() {
        // `+x` goes down and to the right on the screen, `+y` down and to the left: their
        // difference goes to the right.
        let screen_right = audio_space(WorldPos::new(1.0, -1.0, 0.0)).normalize();
        assert!(listener_axis(Vec3::X).abs_diff_eq(screen_right, 1e-6));
        let (left, right) = ear_gains(WorldPos::ZERO, WorldPos::new(3.0, -3.0, 0.0));
        assert!(right > 0.9 && left < 0.4, "left {left}, right {right}");
    }

    #[test]
    fn the_listener_looks_down_with_its_head_up_the_screen() {
        let up_the_screen = audio_space(WorldPos::new(-1.0, -1.0, 0.0)).normalize();
        assert!(listener_axis(Vec3::Y).abs_diff_eq(up_the_screen, 1e-6));
        let down = audio_space(WorldPos::new(0.0, 0.0, -1.0));
        assert!(listener_axis(Vec3::NEG_Z).abs_diff_eq(down, 1e-6));
    }

    #[test]
    fn a_sound_on_the_listener_is_heard_in_both_ears() {
        let entity = WorldPos::new(5.0, 2.0, 0.0);
        let (left, right) = ear_gains(entity, entity);
        assert!((left - right).abs() < 1e-4, "left {left}, right {right}");
        // Close to the gain of a sound straight in front, `0.25 + 0.75 × (1 + sin 22.5°) / 2`.
        assert!(left > 0.7, "left {left}");
    }

    #[test]
    fn sounds_up_and_down_the_screen_are_heard_alike() {
        let entity = WorldPos::ZERO;
        let up = ear_gains(entity, WorldPos::new(-2.0, -2.0, 0.0));
        let down = ear_gains(entity, WorldPos::new(2.0, 2.0, 0.0));
        assert!((up.0 - down.0).abs() < 1e-4 && (up.1 - down.1).abs() < 1e-4);
        assert!((up.0 - up.1).abs() < 1e-4);
    }

    #[test]
    fn volumes_become_decibels() {
        assert!(decibels(1.0).0.abs() < 1e-6);
        assert!((decibels(0.1).0 + 20.0).abs() < 1e-4);
        assert_eq!(decibels(0.0), Decibels::SILENCE);
    }
}
