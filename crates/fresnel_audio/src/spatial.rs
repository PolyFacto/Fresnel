//! Sounds in the world: where they are heard from, how loud and on which side the listener hears them.

use fresnel_core::math::Vec3;
use fresnel_ecs::Entity;

use crate::voices::{Voice, VoiceTable};

/// How far to one side a sound goes at most, from 0 (the center) to 1 (one ear only): a sound fully to the right
/// still reaches the left ear at a fifth of its volume, as around a real head. Sounds in one ear only tire players
/// in headphones.
const MAX_PAN: f32 = 0.8;
/// The smallest change of a placed voice's gain or pan sent to the mixer: below it, nobody hears the difference,
/// and a sound standing still sends nothing.
const PLACE_THRESHOLD: f32 = 1e-3;

/// Where a sound is heard from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// The same wherever the listener stands, in both ears: music, the interface.
    Everywhere,
    /// A point of the world, in meters: it fades with its distance to the [`Listener`], and is heard on its side.
    At(Vec3),
    /// An entity, which it follows while it plays, drawn where its `Position` is drawn; it starts `from` where the
    /// entity stands, and stays where the entity last stood once the entity lost its `Position` or was despawned.
    Following {
        /// The entity it follows.
        entity: Entity,
        /// Where the entity stands as the sound starts, in meters: its position as the frame draws it.
        from: Vec3,
    },
}

/// How a placed sound fades with its distance to the listener: at full volume up to `near_m`, silent from
/// `far_m`, and in between falling as real sounds do, inversely to the distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attenuation {
    /// The distance up to which it plays at full volume, in meters. Within it, it also moves to its side
    /// gradually, rather than jumping from one ear to the other as it passes the listener.
    pub near_m: f32,
    /// The distance from which it is silent, in meters.
    pub far_m: f32,
}

impl Attenuation {
    /// Full volume within 2 m, silence from 40 m: a small scene seen from above, the listener in its middle.
    pub const DEFAULT: Self = Self {
        near_m: 2.0,
        far_m: 40.0,
    };

    /// The gain of a sound `distance` meters from the listener, from 1 to 0.
    #[must_use]
    pub fn gain(&self, distance: f32) -> f32 {
        let near = self.near_m.max(f32::MIN_POSITIVE);
        if distance <= near {
            return 1.0;
        }
        if distance >= self.far_m {
            return 0.0;
        }
        // `near / distance`, shifted and scaled so that it falls to 0 at `far_m` rather than never.
        let at_far = near / self.far_m;
        ((near / distance - at_far) / (1.0 - at_far)).clamp(0.0, 1.0)
    }
}

impl Default for Attenuation {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Where the player hears the world from, which the game places: in a game seen from far above (isometric), the
/// point of the ground the camera looks at, or the character the player follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    /// Where it stands, in meters.
    pub position: Vec3,
    /// Its right: a direction, of any length, that sounds are heard in the right ear from. For a camera, the
    /// camera's right, so that what is on the right of the screen is heard on the right.
    pub right: Vec3,
}

impl Default for Listener {
    /// At the origin, its right along X.
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            right: Vec3::X,
        }
    }
}

/// How a placed sound reaches the listener.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Heard {
    /// What its volume is multiplied by.
    pub(crate) gain: f32,
    /// Where it stands between the ears, from -1 (left) to 1 (right).
    pub(crate) pan: f32,
}

impl Heard {
    /// A sound heard [everywhere](Place::Everywhere): as it is.
    pub(crate) const UNPLACED: Self = Self {
        gain: 1.0,
        pan: 0.0,
    };

    /// Whether the listener would hear a difference from `other`.
    fn differs(self, other: Self) -> bool {
        (self.gain - other.gain).abs() > PLACE_THRESHOLD
            || (self.pan - other.pan).abs() > PLACE_THRESHOLD
    }
}

impl Listener {
    /// How a sound at `position`, fading as `attenuation` says, reaches the listener.
    pub(crate) fn hear(&self, position: Vec3, attenuation: &Attenuation) -> Heard {
        let offset = position - self.position;
        let distance = offset.length();
        let side = offset.dot(self.right.normalize_or_zero()) / distance.max(attenuation.near_m);
        Heard {
            gain: attenuation.gain(distance),
            pan: MAX_PAN * side.clamp(-1.0, 1.0),
        }
    }
}

/// A voice heard from a place of the world.
#[derive(Clone, Copy, Debug)]
struct PlacedVoice {
    voice: Voice,
    /// The entity it follows, if any.
    entity: Option<Entity>,
    position: Vec3,
    attenuation: Attenuation,
    /// Its own volume, as the game set it, before its distance's gain.
    volume: f32,
    /// How the mixer was last told it is heard.
    sent: Heard,
}

/// How a voice starts, in the world.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedStart {
    pub(crate) place: Place,
    pub(crate) attenuation: Attenuation,
    /// Its own volume, before its distance's gain.
    pub(crate) volume: f32,
    /// How it is heard as it starts ([`PlacedVoices::hear`]).
    pub(crate) heard: Heard,
}

/// A change of a placed voice for the mixer: its volume heard, and its pan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub(crate) voice: Voice,
    pub(crate) volume: f32,
    pub(crate) pan: f32,
}

/// The voices heard from places of the world, by voice slot.
pub(crate) struct PlacedVoices {
    slots: Vec<Option<PlacedVoice>>,
    listener: Listener,
}

impl PlacedVoices {
    /// Room for `slots` voice slots, the listener at its default place.
    pub(crate) fn new(slots: usize) -> Self {
        Self {
            slots: vec![None; slots],
            listener: Listener::default(),
        }
    }

    pub(crate) fn listener(&self) -> &Listener {
        &self.listener
    }

    /// Places the listener: voices are heard from it at their next [`place`](Self::place).
    pub(crate) fn set_listener(&mut self, listener: Listener) {
        self.listener = listener;
    }

    /// How a sound starting from `place`, fading as `attenuation` says, is heard.
    pub(crate) fn hear(&self, place: Place, attenuation: &Attenuation) -> Heard {
        match place {
            Place::Everywhere => Heard::UNPLACED,
            Place::At(position) | Place::Following { from: position, .. } => {
                self.listener.hear(position, attenuation)
            }
        }
    }

    /// Records `voice`, started as `start` says.
    pub(crate) fn start(&mut self, voice: Voice, start: PlacedStart) {
        let PlacedStart {
            place,
            attenuation,
            volume,
            heard,
        } = start;
        self.slots[voice.slot()] = match place {
            Place::Everywhere => None,
            Place::At(position) => Some((position, None)),
            Place::Following { entity, from } => Some((from, Some(entity))),
        }
        .map(|(position, entity)| PlacedVoice {
            voice,
            entity,
            position,
            attenuation,
            volume,
            sent: heard,
        });
    }

    /// The volume `voice` is heard at once its own volume is `volume`: `volume` unless it is placed.
    pub(crate) fn set_volume(&mut self, voice: Voice, volume: f32) -> f32 {
        match self.placed_mut(voice) {
            Some(placed) => {
                placed.volume = volume;
                volume * placed.sent.gain
            }
            None => volume,
        }
    }

    /// The voices following an entity, and the entity each follows.
    pub(crate) fn followed(&self) -> impl Iterator<Item = (Voice, Entity)> {
        self.slots
            .iter()
            .flatten()
            .filter_map(|placed| placed.entity.map(|entity| (placed.voice, entity)))
    }

    /// Moves the voices following entities to `positions`, forgets the voices of `voices` that are over, and
    /// calls `change` for each placed voice now heard differently, whose volume it gives `voices` to rank it.
    pub(crate) fn place(
        &mut self,
        positions: &[(Voice, Vec3)],
        voices: &mut VoiceTable,
        mut change: impl FnMut(Placement),
    ) {
        for &(voice, position) in positions {
            if let Some(placed) = self.placed_mut(voice) {
                placed.position = position;
            }
        }
        for slot in &mut self.slots {
            let Some(placed) = slot else {
                continue;
            };
            if !voices.is_alive(placed.voice) {
                *slot = None;
                continue;
            }
            let heard = self.listener.hear(placed.position, &placed.attenuation);
            if heard.differs(placed.sent) {
                placed.sent = heard;
                let volume = placed.volume * heard.gain;
                voices.set_volume(placed.voice, volume);
                change(Placement {
                    voice: placed.voice,
                    volume,
                    pan: heard.pan,
                });
            }
        }
    }

    fn placed_mut(&mut self, voice: Voice) -> Option<&mut PlacedVoice> {
        self.slots[voice.slot()]
            .as_mut()
            .filter(|placed| placed.voice == voice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUNDING: f32 = 1e-6;

    #[test]
    fn a_sound_is_at_full_volume_up_to_near_and_silent_from_far() {
        let attenuation = Attenuation {
            near_m: 2.0,
            far_m: 20.0,
        };
        assert_eq!(attenuation.gain(0.0), 1.0);
        assert_eq!(attenuation.gain(2.0), 1.0);
        assert_eq!(attenuation.gain(20.0), 0.0);
        assert_eq!(attenuation.gain(100.0), 0.0);
        // Halfway in `near / distance`: 4 m gives 0.5 - 0.1, scaled by 1 / 0.9.
        assert!((attenuation.gain(4.0) - 0.4 / 0.9).abs() < ROUNDING);
        assert!(attenuation.gain(3.0) > attenuation.gain(4.0));
    }

    #[test]
    fn a_sound_is_heard_on_its_side_of_the_listener() {
        let listener = Listener {
            position: Vec3::new(10.0, 0.0, 0.0),
            right: Vec3::new(0.0, -2.0, 0.0),
        };
        let attenuation = Attenuation::DEFAULT;
        let right = listener.hear(Vec3::new(10.0, -10.0, 0.0), &attenuation);
        assert!((right.pan - MAX_PAN).abs() < ROUNDING);
        let left = listener.hear(Vec3::new(10.0, 10.0, 0.0), &attenuation);
        assert!((left.pan + MAX_PAN).abs() < ROUNDING);
        assert_eq!(
            listener.hear(Vec3::new(20.0, 0.0, 0.0), &attenuation).pan,
            0.0
        );
        // Within `near_m`, it moves to its side gradually.
        let close = listener.hear(Vec3::new(10.0, -1.0, 0.0), &attenuation);
        assert!((close.pan - MAX_PAN / 2.0).abs() < ROUNDING);
        assert_eq!(close.gain, 1.0);
    }
}
