//! Which lights cast shadows this frame, and the slot each one's shadows are kept in (ADR 0083): every light casting
//! shadows that the camera may show, the directional light included, up to [`MAX_SHADOW_SLOTS`] of them. Each casts
//! through shadow maps of its own (`shadow_maps.rs`); then each place of the screen marches the few of them that
//! light it most (`shaders/shadow_march.wgsl`), naming them by their slot.
//!
//! A light keeps its slot from frame to frame while the camera may show it, so that the shadows' history, which
//! follows each light by its slot, stays its own; a light out of view gives its slot up at once, and the next light
//! taking it starts that slot's history again.

use fresnel_core::math::Vec3;

use crate::light_list::{GpuLight, GpuLightShape, LightEntry, LightId};
use crate::shadow_maps::PointMaps;

/// The most lights casting shadows that the camera may show at once, the directional light included: a slot each,
/// a bit each of [`ShadowSlots::new_slots`]. Beyond, lights light without their shadows.
pub(crate) const MAX_SHADOW_SLOTS: usize = u32::BITS as usize;

/// A light that may cast shadows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ShadowLight {
    /// The directional light, towards `direction`, a unit vector, of `illuminance_lux` (its luminance).
    Sun {
        direction: Vec3,
        illuminance_lux: f32,
    },
    /// A light at a point, `position`, casting through `maps` what stands within `range_m` of it, `index`-th of
    /// the frame's lights in view: a point, spot or area light, as the lighting reads it (`record` and `shape`).
    Point {
        position: Vec3,
        range_m: f32,
        maps: PointMaps,
        index: usize,
        record: GpuLight,
        shape: GpuLightShape,
    },
}

/// Who a slot belongs to, kept from frame to frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Sun,
    /// A point, spot or area light.
    Light(LightId),
}

/// A light that may cast shadows this frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Candidate {
    owner: Owner,
    light: ShadowLight,
}

impl Candidate {
    /// The directional light, towards `direction`, of `illuminance_lux` (its luminance).
    pub(crate) fn sun(direction: Vec3, illuminance_lux: f32) -> Self {
        Self {
            owner: Owner::Sun,
            light: ShadowLight::Sun {
                direction,
                illuminance_lux,
            },
        }
    }

    /// `entry`, `index`-th of the frame's lights in view.
    pub(crate) fn point(entry: &LightEntry, index: usize) -> Self {
        let (maps, range_m) = entry.shadow_maps();
        Self {
            owner: Owner::Light(entry.id),
            light: ShadowLight::Point {
                position: entry.light.position,
                range_m,
                maps,
                index,
                record: entry.light,
                shape: entry.shape,
            },
        }
    }
}

/// A slot of the frame: the light casting shadows from it, and whether it just took it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    pub(crate) light: ShadowLight,
    /// Whether the light took the slot this frame: the slot's history belongs to another light, or none.
    pub(crate) is_new: bool,
}

/// The slots' owners, kept from frame to frame, the frame's candidates, and its slots.
#[derive(Debug, Default)]
pub(crate) struct ShadowSlots {
    owners: [Option<Owner>; MAX_SHADOW_SLOTS],
    candidates: Vec<Candidate>,
    slots: [Option<Slot>; MAX_SHADOW_SLOTS],
    /// Candidates left without a slot this frame: every slot was taken.
    left_out: usize,
}

impl ShadowSlots {
    /// Starts a frame: no candidate yet.
    pub(crate) fn clear(&mut self) {
        self.candidates.clear();
    }

    /// Adds a light that may cast shadows this frame: the first offered take the free slots first.
    pub(crate) fn offer(&mut self, candidate: Candidate) {
        self.candidates.push(candidate);
    }

    /// Gives each candidate a slot: the one it held, or the first free one, in the order they were offered. A
    /// slot whose light is no longer a candidate is freed first.
    pub(crate) fn assign(&mut self) {
        for owner in &mut self.owners {
            if owner.is_some_and(|held| !self.candidates.iter().any(|c| c.owner == held)) {
                *owner = None;
            }
        }
        self.slots = [None; MAX_SHADOW_SLOTS];
        self.left_out = 0;
        for candidate in &self.candidates {
            let held = self
                .owners
                .iter()
                .position(|&owner| owner == Some(candidate.owner));
            let (slot, is_new) = match held {
                Some(slot) => (slot, false),
                None => match self.owners.iter().position(Option::is_none) {
                    Some(free) => (free, true),
                    None => {
                        self.left_out += 1;
                        continue;
                    }
                },
            };
            self.owners[slot] = Some(candidate.owner);
            self.slots[slot] = Some(Slot {
                light: candidate.light,
                is_new,
            });
        }
    }

    /// The frame's slots, from the last [`assign`](Self::assign).
    pub(crate) fn slots(&self) -> &[Option<Slot>; MAX_SHADOW_SLOTS] {
        &self.slots
    }

    /// The slots up to the last one holding a light: the others hold none.
    pub(crate) fn slot_count(&self) -> usize {
        self.slots
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |last| last + 1)
    }

    /// A bit per slot whose light just took it, slot `s` at bit `s`.
    pub(crate) fn new_slots(&self) -> u32 {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.is_some_and(|slot| slot.is_new))
            .fold(0, |bits, (slot, _)| bits | 1 << slot)
    }

    /// The slot of the directional light, if it casts shadows.
    pub(crate) fn sun_slot(&self) -> Option<usize> {
        self.slots.iter().position(|slot| {
            matches!(
                slot,
                Some(Slot {
                    light: ShadowLight::Sun { .. },
                    ..
                })
            )
        })
    }

    /// Candidates of the last [`assign`](Self::assign) left without a slot.
    pub(crate) fn left_out(&self) -> usize {
        self.left_out
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::color::Color;
    use crate::light::PointLight;

    /// The point light of entity index `entity`, a candidate.
    fn point(entity: u32) -> Candidate {
        let light = PointLight::new(Color::WHITE, 4.0 * PI, 1.0);
        Candidate::point(&LightEntry::point(entity, &light, Vec3::ZERO), 0)
    }

    /// Assigns the slots to `candidates`; returns the slot of each, in order.
    fn assign(slots: &mut ShadowSlots, candidates: &[Candidate]) -> Vec<Option<usize>> {
        slots.clear();
        for candidate in candidates {
            slots.offer(*candidate);
        }
        slots.assign();
        candidates
            .iter()
            .map(|candidate| {
                slots
                    .owners
                    .iter()
                    .position(|&owner| owner == Some(candidate.owner))
            })
            .collect()
    }

    #[test]
    fn every_candidate_takes_a_slot_of_its_own() {
        let mut slots = ShadowSlots::default();
        let sun = Candidate::sun(Vec3::Z, 0.4);
        let taken = assign(&mut slots, &[sun, point(1), point(2)]);
        assert_eq!(taken, [Some(0), Some(1), Some(2)]);
        assert_eq!(slots.sun_slot(), Some(0));
        assert_eq!(slots.slot_count(), 3);
        assert_eq!(slots.new_slots(), 0b111);
    }

    #[test]
    fn a_light_keeps_its_slot_while_others_come_and_go() {
        let mut slots = ShadowSlots::default();
        assign(&mut slots, &[point(1), point(2), point(3)]);
        let taken = assign(&mut slots, &[point(3), point(4)]);
        assert_eq!(taken[0], Some(2), "light 3 keeps its slot");
        assert_eq!(taken[1], Some(0), "light 4 takes the first one freed");
        assert_eq!(
            slots.new_slots(),
            0b001,
            "only light 4's history starts again"
        );
        let again = assign(&mut slots, &[point(3), point(4)]);
        assert_eq!(again, taken);
        assert_eq!(slots.new_slots(), 0);
    }

    #[test]
    fn beyond_the_slots_lights_cast_no_shadow() {
        let mut slots = ShadowSlots::default();
        let lights: Vec<Candidate> = (0..MAX_SHADOW_SLOTS as u32 + 2).map(point).collect();
        let taken = assign(&mut slots, &lights);
        assert_eq!(taken.iter().flatten().count(), MAX_SHADOW_SLOTS);
        assert_eq!(slots.left_out(), 2);
        assert_eq!(
            taken[MAX_SHADOW_SLOTS], None,
            "the last offered are left out"
        );
        assert_eq!(slots.slot_count(), MAX_SHADOW_SLOTS);
    }

    #[test]
    fn without_candidates_every_slot_is_free() {
        let mut slots = ShadowSlots::default();
        assign(&mut slots, &[point(1)]);
        assign(&mut slots, &[]);
        assert_eq!(slots.slot_count(), 0);
        assert_eq!(slots.sun_slot(), None);
    }
}
