//! Which lights cast shadows this frame (ADR 0053): at most [`ShadowQuality::max_lights`](crate::ShadowQuality),
//! each in a channel of the shadow pass's images, chosen among the directional light and the point, spot and area
//! lights in view that cast shadows by how much they light where the camera looks. A spot light, or an area light
//! from its center, casts from its position as a point light does, through maps of its own shape
//! ([`PointMaps`]).
//!
//! A light keeps its channel from frame to frame while it stays a candidate, so that the shadows' history in that
//! channel stays its own; another takes its place only when it lights far more, so that two lights of about the
//! same weight do not swap their shadows back and forth. A light giving its channel up while still in view fades
//! its shadows out first, and the light taking it fades them in, so that no shadow pops in or out.

use fresnel_core::math::Vec3;

use crate::color::luminance;
use crate::light_list::{LightEntry, LightId};
use crate::shadow_maps::PointMaps;
use crate::shadows::MAX_SHADOWED_LIGHTS;

/// Channels of the shadow pass's images: one light each.
pub(crate) const SHADOW_CHANNELS: usize = MAX_SHADOWED_LIGHTS as usize;

/// How many times more a light must light where the camera looks than the weakest of those casting shadows to
/// take its channel.
const TAKEOVER_RATIO: f32 = 2.0;

/// Squared meters below which a light at a place is taken as this near where the camera looks: 1 m, so that a light
/// passing through it does not outweigh every other.
const MIN_DISTANCE_SQUARED_M2: f32 = 1.0;

/// Seconds a light's shadows take to fade out of its channel, or into it: quick enough that a light taking a
/// channel soon shows its shadows, slow enough that the eye sees a fade instead of a pop.
pub(crate) const SHADOW_FADE_SECS: f32 = 0.25;

/// A light that may cast shadows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ShadowLight {
    /// The directional light, towards `direction`, a unit vector.
    Sun { direction: Vec3 },
    /// A light at a point, `position`, casting through `maps` what stands within `range_m` of it, `index`-th of
    /// the frame's lights in view: a point, spot or area light.
    Point {
        position: Vec3,
        range_m: f32,
        maps: PointMaps,
        index: usize,
    },
}

/// Who a channel belongs to, kept from frame to frame.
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
    pub(crate) light: ShadowLight,
    /// How much it lights where the camera looks, lux.
    weight: f32,
}

impl Candidate {
    /// The directional light, towards `direction`, of `illuminance_lux`.
    pub(crate) fn sun(direction: Vec3, illuminance_lux: f32) -> Self {
        Self {
            owner: Owner::Sun,
            light: ShadowLight::Sun { direction },
            weight: illuminance_lux,
        }
    }

    /// `entry`, `index`-th of the frame's lights in view, seen from `target`, where the camera looks: a spot light
    /// weighs what its cone lets out towards it, an area light its intensity towards it from its center.
    pub(crate) fn point(entry: &LightEntry, index: usize, target: Vec3) -> Self {
        let light = &entry.light;
        let position = light.position;
        let distance_squared = position
            .distance_squared(target)
            .max(MIN_DISTANCE_SQUARED_M2);
        let share = entry.share_towards((target - position).normalize_or_zero());
        let (maps, range_m) = entry.shadow_maps();
        Self {
            owner: Owner::Light(entry.id),
            light: ShadowLight::Point {
                position,
                range_m,
                maps,
                index,
            },
            weight: luminance(light.intensity_cd) * share / distance_squared,
        }
    }
}

/// A channel of the frame: the light casting shadows in it, whether it just took it, and how much its shadows show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Channel {
    pub(crate) light: ShadowLight,
    /// Whether the light took the channel this frame: the channel's history belongs to another light, or none.
    pub(crate) is_new: bool,
    /// From 0, its shadows hidden, to 1, wholly shown: fading in after it took the channel, out before it gives it
    /// up.
    pub(crate) strength: f32,
}

/// The channels' owners and how much their shadows show, kept from frame to frame, and the frame's candidates.
#[derive(Debug, Default)]
pub(crate) struct ShadowCasters {
    owners: [Option<Owner>; SHADOW_CHANNELS],
    strengths: [f32; SHADOW_CHANNELS],
    candidates: Vec<Candidate>,
    channels: [Option<Channel>; SHADOW_CHANNELS],
}

impl ShadowCasters {
    /// Starts a frame: no candidate yet.
    pub(crate) fn clear(&mut self) {
        self.candidates.clear();
    }

    /// Adds a light that may cast shadows this frame.
    pub(crate) fn offer(&mut self, candidate: Candidate) {
        if candidate.weight > 0.0 {
            self.candidates.push(candidate);
        }
    }

    /// Gives a channel to at most `max_lights` of the candidates: those keeping theirs first, then the most
    /// lighting; one takes the channel of the weakest when it lights [`TAKEOVER_RATIO`] times more. `fade` is the
    /// share of a whole fade the frame lasts ([`SHADOW_FADE_SECS`]), 1 or more for none: a light losing its
    /// channel while still a candidate keeps it until its shadows faded out, and the light taking it fades them in.
    pub(crate) fn choose(&mut self, max_lights: usize, fade: f32) {
        let max_lights = max_lights.min(SHADOW_CHANNELS);
        // The most lighting first, so that each step below takes the best of what remains.
        self.candidates
            .sort_unstable_by(|a, b| b.weight.total_cmp(&a.weight));
        let mut kept: [Option<(Owner, f32)>; SHADOW_CHANNELS] = [None; SHADOW_CHANNELS];
        for (channel, owner) in self.owners.iter().enumerate() {
            kept[channel] = owner
                .and_then(|owner| self.find(owner))
                .map(|candidate| (candidate.owner, candidate.weight));
        }
        // Too many kept (the limit went down): the weakest give their channel up.
        while kept.iter().flatten().count() > max_lights {
            let weakest = weakest_channel(&kept).expect("more than none kept");
            kept[weakest] = None;
        }
        for candidate in &self.candidates {
            // Kept, or fading out of a channel it gave up: a light holds one channel at a time.
            if kept
                .iter()
                .flatten()
                .any(|(owner, _)| *owner == candidate.owner)
                || self.owners.contains(&Some(candidate.owner))
            {
                continue;
            }
            let free = kept.iter().position(Option::is_none);
            let count = kept.iter().flatten().count();
            let channel = match free {
                Some(free) if count < max_lights => Some(free),
                _ => weakest_channel(&kept).filter(|&weakest| {
                    kept[weakest]
                        .is_some_and(|(_, weight)| candidate.weight > weight * TAKEOVER_RATIO)
                }),
            };
            let Some(channel) = channel else {
                // The candidates come the most lighting first: none after this one takes a channel either.
                break;
            };
            kept[channel] = Some((candidate.owner, candidate.weight));
        }
        for channel in 0..SHADOW_CHANNELS {
            let target = kept[channel].map(|(owner, _)| owner);
            let holder = self.owners[channel];
            let is_holder_a_candidate = holder.is_some_and(|holder| self.find(holder).is_some());
            let strength = self.strengths[channel];
            let (owner, is_new, strength) = if holder == target {
                (holder, false, (strength + fade).min(1.0))
            } else if is_holder_a_candidate && strength > fade {
                // Giving the channel up while still in view: its shadows fade out first.
                (holder, false, strength - fade)
            } else {
                // The holder's shadows faded out, or it is gone: the target takes the channel, its shadows hidden.
                (target, target.is_some(), 0.0)
            };
            self.strengths[channel] = strength;
            self.channels[channel] = owner.map(|owner| Channel {
                light: self.find(owner).expect("owners are candidates").light,
                is_new,
                strength,
            });
            self.owners[channel] = owner;
        }
    }

    /// The frame's candidate of `owner`, if it is one.
    fn find(&self, owner: Owner) -> Option<&Candidate> {
        self.candidates
            .iter()
            .find(|candidate| candidate.owner == owner)
    }

    /// The frame's channels, from the last [`choose`](Self::choose).
    pub(crate) fn channels(&self) -> &[Option<Channel>; SHADOW_CHANNELS] {
        &self.channels
    }

    /// The channel of the directional light, if it casts shadows.
    pub(crate) fn sun_channel(&self) -> Option<usize> {
        self.owners
            .iter()
            .position(|owner| *owner == Some(Owner::Sun))
    }

    /// The channel of the point light of entity index `entity`, if it casts shadows.
    #[cfg(test)]
    fn point_channel(&self, entity: u32) -> Option<usize> {
        self.owners
            .iter()
            .position(|owner| *owner == Some(owner_of(entity)))
    }
}

/// The kept channel whose light lights least, if any.
fn weakest_channel(kept: &[Option<(Owner, f32)>; SHADOW_CHANNELS]) -> Option<usize> {
    kept.iter()
        .enumerate()
        .filter_map(|(channel, owner)| owner.map(|(_, weight)| (channel, weight)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(channel, _)| channel)
}

/// The owner of the point light of entity index `entity`.
#[cfg(test)]
fn owner_of(entity: u32) -> Owner {
    Owner::Light(LightId {
        entity,
        kind: crate::light_list::LightKind::Point,
    })
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::color::Color;
    use crate::light::{AreaLight, PointLight, SpotLight};

    /// A point light of entity index `entity` lighting `weight` lux where the camera looks, from within a meter.
    fn point(entity: u32, weight: f32) -> Candidate {
        Candidate::point(&light(entity, Vec3::ZERO, weight), 0, Vec3::ZERO)
    }

    /// The lumens of a bare bulb of `intensity_cd` candelas.
    fn lumens(intensity_cd: f32) -> f32 {
        intensity_cd * 4.0 * PI
    }

    /// A white point light of entity index `entity` at `position` of `intensity_cd`.
    fn light(entity: u32, position: Vec3, intensity_cd: f32) -> LightEntry {
        let light = PointLight::new(Color::WHITE, lumens(intensity_cd), 1.0);
        LightEntry::point(entity, &light, position)
    }

    /// Chooses among `candidates`, at most `max_lights`, without fading; returns the owners of each channel.
    fn choose(
        casters: &mut ShadowCasters,
        candidates: &[Candidate],
        max_lights: usize,
    ) -> [Option<Owner>; SHADOW_CHANNELS] {
        choose_fading(casters, candidates, max_lights, 1.0)
    }

    /// Chooses among `candidates`, at most `max_lights`, over a frame lasting `fade` of a fade; returns the owners
    /// of each channel.
    fn choose_fading(
        casters: &mut ShadowCasters,
        candidates: &[Candidate],
        max_lights: usize,
        fade: f32,
    ) -> [Option<Owner>; SHADOW_CHANNELS] {
        casters.clear();
        for candidate in candidates {
            casters.offer(*candidate);
        }
        casters.choose(max_lights, fade);
        casters.owners
    }

    fn chosen(owners: &[Option<Owner>; SHADOW_CHANNELS]) -> Vec<Owner> {
        let mut chosen: Vec<Owner> = owners.iter().flatten().copied().collect();
        chosen.sort();
        chosen
    }

    #[test]
    fn the_most_lighting_cast_shadows() {
        let mut casters = ShadowCasters::default();
        let owners = choose(
            &mut casters,
            &[point(1, 1.0), point(2, 10.0), point(3, 5.0), point(4, 0.5)],
            2,
        );
        assert_eq!(chosen(&owners), [owner_of(2), owner_of(3)]);
        assert!(casters.point_channel(2).is_some());
        assert_eq!(casters.point_channel(1), None);
    }

    #[test]
    fn without_a_sun_every_channel_goes_to_point_lights() {
        let mut casters = ShadowCasters::default();
        let lights: Vec<Candidate> = (0..6).map(|id| point(id, 1.0 + id as f32)).collect();
        let owners = choose(&mut casters, &lights, SHADOW_CHANNELS);
        assert_eq!(chosen(&owners).len(), SHADOW_CHANNELS);
        assert_eq!(casters.sun_channel(), None);
    }

    #[test]
    fn the_sun_competes_by_what_it_lights() {
        let mut casters = ShadowCasters::default();
        let moon = Candidate::sun(Vec3::Z, 0.4);
        let owners = choose(&mut casters, &[moon, point(1, 7.0), point(2, 6.0)], 2);
        assert_eq!(chosen(&owners), [owner_of(1), owner_of(2)]);
        let day = Candidate::sun(Vec3::Z, 100_000.0);
        let owners = choose(&mut ShadowCasters::default(), &[day, point(1, 7.0)], 1);
        assert_eq!(chosen(&owners), [Owner::Sun]);
    }

    #[test]
    fn a_light_that_lights_nothing_casts_no_shadow() {
        let mut casters = ShadowCasters::default();
        let owners = choose(&mut casters, &[Candidate::sun(Vec3::Z, 0.0)], 1);
        assert_eq!(chosen(&owners), []);
    }

    #[test]
    fn a_light_keeps_its_channel_unless_another_lights_far_more() {
        let mut casters = ShadowCasters::default();
        let first = choose(&mut casters, &[point(1, 4.0), point(2, 3.0)], 1);
        assert_eq!(chosen(&first), [owner_of(1)]);
        // Light 2 now lights more, but not twice as much: light 1 keeps its channel.
        let second = choose(&mut casters, &[point(1, 4.0), point(2, 6.0)], 1);
        assert_eq!(second, first);
        assert!(
            !casters
                .channels()
                .iter()
                .flatten()
                .any(|channel| channel.is_new)
        );
        // Twice as much: it takes the channel, whose history is no longer the light's.
        let third = choose(&mut casters, &[point(1, 4.0), point(2, 9.0)], 1);
        assert_eq!(chosen(&third), [owner_of(2)]);
        assert_eq!(third, [first[0].map(|_| owner_of(2)), None, None, None]);
        assert!(
            casters
                .channels()
                .iter()
                .flatten()
                .all(|channel| channel.is_new)
        );
    }

    #[test]
    fn a_light_keeps_the_same_channel_while_others_come_and_go() {
        let mut casters = ShadowCasters::default();
        choose(&mut casters, &[point(1, 1.0), point(2, 2.0)], 3);
        let channel = casters.point_channel(1);
        choose(&mut casters, &[point(1, 1.0), point(3, 9.0)], 3);
        assert_eq!(casters.point_channel(1), channel);
        assert_eq!(casters.point_channel(2), None);
    }

    #[test]
    fn a_lower_limit_drops_the_weakest() {
        let mut casters = ShadowCasters::default();
        let lights = [point(1, 1.0), point(2, 2.0), point(3, 3.0)];
        choose(&mut casters, &lights, 3);
        let owners = choose(&mut casters, &lights, 1);
        assert_eq!(chosen(&owners), [owner_of(3)]);
    }

    #[test]
    fn a_light_giving_its_channel_up_fades_its_shadows_out_then_the_next_fades_them_in() {
        let mut casters = ShadowCasters::default();
        let quarter = 0.25;
        let strength =
            |casters: &ShadowCasters| casters.channels()[0].map(|channel| channel.strength);
        let before = [point(1, 4.0)];
        // Taken, its shadows hidden, then a quarter more each frame.
        for _ in 0..5 {
            choose_fading(&mut casters, &before, 1, quarter);
        }
        assert_eq!(strength(&casters), Some(1.0));
        // Light 2 lights far more: light 1 keeps the channel while its shadows fade out.
        let after = [point(1, 4.0), point(2, 40.0)];
        for expected in [0.75, 0.5, 0.25] {
            let owners = choose_fading(&mut casters, &after, 1, quarter);
            assert_eq!(chosen(&owners), [owner_of(1)]);
            assert_eq!(strength(&casters), Some(expected));
        }
        // Faded out: light 2 takes the channel, its shadows hidden, then fading in.
        let owners = choose_fading(&mut casters, &after, 1, quarter);
        assert_eq!(chosen(&owners), [owner_of(2)]);
        assert!(casters.channels()[0].is_some_and(|channel| channel.is_new));
        assert_eq!(strength(&casters), Some(0.0));
        choose_fading(&mut casters, &after, 1, quarter);
        assert_eq!(strength(&casters), Some(0.25));
    }

    #[test]
    fn a_light_gone_gives_its_channel_at_once() {
        let mut casters = ShadowCasters::default();
        choose_fading(&mut casters, &[point(1, 4.0)], 1, 0.25);
        let owners = choose_fading(&mut casters, &[point(2, 1.0)], 1, 0.25);
        assert_eq!(chosen(&owners), [owner_of(2)]);
    }

    #[test]
    fn nearer_lights_weigh_more() {
        let target = Vec3::ZERO;
        let near = Candidate::point(&light(1, Vec3::X * 2.0, 10.0), 0, target);
        let far = Candidate::point(&light(2, Vec3::X * 4.0, 10.0), 1, target);
        assert!((near.weight / far.weight - 4.0).abs() < 1e-5);
        let inside = Candidate::point(&light(3, Vec3::ZERO, 10.0), 2, target);
        assert!((inside.weight - 10.0).abs() < 1e-4, "taken as 1 m away");
    }

    #[test]
    fn a_spot_light_weighs_what_its_cone_lets_out_where_the_camera_looks() {
        let target = Vec3::ZERO;
        let above = Vec3::Z * 2.0;
        let spot = |aim_elevation| {
            let light = SpotLight::new(Color::WHITE, lumens(10.0), 5.0).aimed(0.0, aim_elevation);
            Candidate::point(&LightEntry::spot(1, &light, above), 0, target)
        };
        let bulb = Candidate::point(&light(2, above, 10.0), 1, target);
        assert!((spot(SpotLight::STRAIGHT_DOWN).weight - bulb.weight).abs() < 1e-4);
        assert!(spot(0.0).weight.abs() < f32::EPSILON, "aimed away");
    }

    #[test]
    fn an_area_light_weighs_its_intensity_towards_where_the_camera_looks() {
        let target = Vec3::ZERO;
        let above = Vec3::Z * 2.0;
        // Φ / π candelas along its normal, falling with the cosine: as bright straight below as a bulb of 4 Φ.
        let panel = |aim_heading, aim_elevation| {
            let light = AreaLight::new(Color::WHITE, lumens(10.0), 5.0, 1.0, 1.0)
                .aimed(aim_heading, aim_elevation);
            Candidate::point(&LightEntry::area(1, &light, above), 0, target)
        };
        let bulb = Candidate::point(&light(2, above, 40.0), 1, target);
        let facing = panel(0.0, -std::f32::consts::FRAC_PI_2).weight;
        assert!((facing - bulb.weight).abs() < 1e-4 * bulb.weight);
        let slanted = panel(0.0, -std::f32::consts::FRAC_PI_4).weight;
        assert!((slanted / facing - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-4);
        assert!(panel(0.0, 0.0).weight.abs() < f32::EPSILON, "seen edge-on");
    }
}
