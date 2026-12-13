//! The volume component, and its weight at a point.

use fresnel_core::math::Vec3;
use fresnel_ecs::Component;

use crate::VolumeShape;

/// A volume, a component: a [`VolumeShape`] at the entity's `Position`, which the other components of the entity
/// (`PostProcess`, `Fog`) apply in, fading out across a margin beyond it. A crypt's mood, a pit's mist, the
/// game's look everywhere.
///
/// Written in scene files as `Volume: (shape: Sphere(radius_m: 3.0), margin_m: 1.0, priority: 1)`; scripts read
/// and write it as any component.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// Its shape.
    pub shape: VolumeShape,
    /// The blend margin, in meters, **outside** the shape: the weight is 1 inside, falling to 0 over this distance
    /// beyond it, by a smoothstep (no visible kink where the fade starts or ends). 0 is a hard edge.
    pub margin_m: f32,
    /// Volumes apply in priority order, the lowest first, so that the highest wins where they overlap; equal
    /// priorities by entity, the smallest first.
    pub priority: i32,
}

impl Component for Volume {}

impl Volume {
    /// A volume of `shape`, with a hard edge, of priority 0.
    #[must_use]
    pub const fn new(shape: VolumeShape) -> Self {
        Self {
            shape,
            margin_m: 0.0,
            priority: 0,
        }
    }

    /// How much `point` stands in the volume, from 0 to 1: 1 inside the shape placed at `position`, falling to 0
    /// across the margin beyond it. A global volume weighs 1 everywhere; another without a position weighs 0.
    #[must_use]
    pub fn weight(&self, position: Option<Vec3>, point: Vec3) -> f32 {
        match (self.shape, position) {
            (VolumeShape::Everywhere, _) => 1.0,
            (_, None) => 0.0,
            (shape, Some(position)) => fade(shape.distance(point - position), self.margin_m),
        }
    }
}

/// The weight `distance` meters outside a shape whose margin is `margin_m`: 1 at the shape, then a smoothstep
/// down to 0 at the margin's end.
fn fade(distance: f32, margin_m: f32) -> f32 {
    if distance <= 0.0 {
        return 1.0;
    }
    if margin_m <= 0.0 {
        return 0.0;
    }
    let across = (distance / margin_m).min(1.0);
    1.0 - across * across * (3.0 - 2.0 * across)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_4;

    use super::*;

    /// Largest rounding error accepted on weights.
    const TOLERANCE: f32 = 1e-5;

    const AT: Vec3 = Vec3::new(10.0, 5.0, 1.0);

    fn with_margin(shape: VolumeShape, margin_m: f32) -> Volume {
        Volume {
            margin_m,
            ..Volume::new(shape)
        }
    }

    fn sphere() -> Volume {
        with_margin(VolumeShape::Sphere { radius_m: 2.0 }, 1.0)
    }

    #[test]
    fn inside_and_on_the_edge_the_weight_is_one() {
        let volume = sphere();
        assert_eq!(volume.weight(Some(AT), AT), 1.0);
        assert_eq!(volume.weight(Some(AT), AT + Vec3::new(0.0, 2.0, 0.0)), 1.0);
    }

    #[test]
    fn across_the_margin_the_weight_falls_smoothly_to_zero() {
        let volume = sphere();
        let at = |distance: f32| volume.weight(Some(AT), AT + Vec3::new(2.0 + distance, 0.0, 0.0));
        assert!((at(0.5) - 0.5).abs() < TOLERANCE, "halfway: {}", at(0.5));
        assert!(at(0.25) > at(0.5) && at(0.5) > at(0.75), "falling");
        // A smoothstep: flat at both ends, so the fade starts and ends without a kink.
        assert!(1.0 - at(0.01) < 1e-3, "{}", at(0.01));
        assert!(at(0.99) < 1e-3, "{}", at(0.99));
        assert_eq!(at(1.0), 0.0);
        assert_eq!(at(5.0), 0.0);
    }

    #[test]
    fn without_a_margin_the_edge_is_hard() {
        let volume = with_margin(VolumeShape::Sphere { radius_m: 2.0 }, 0.0);
        assert_eq!(volume.weight(Some(AT), AT + Vec3::new(2.0, 0.0, 0.0)), 1.0);
        assert_eq!(
            volume.weight(Some(AT), AT + Vec3::new(2.001, 0.0, 0.0)),
            0.0
        );
    }

    #[test]
    fn a_turned_box_s_corner_fades_within_its_margin() {
        // A box of 2 m turned by 45°: its corner lies along +X, √2 m from its center.
        let volume = with_margin(
            VolumeShape::Box {
                size_m: Vec3::splat(2.0),
                heading: FRAC_PI_4,
            },
            1.0,
        );
        let corner = AT + Vec3::new(2.0_f32.sqrt(), 0.0, 0.0);
        assert!((volume.weight(Some(AT), corner) - 1.0).abs() < TOLERANCE);
        let beyond = volume.weight(Some(AT), corner + Vec3::new(0.5, 0.0, 0.0));
        assert!((beyond - 0.5).abs() < TOLERANCE, "{beyond}");
        // Unturned, the same point lies past the face at 1 m: 0.91 m beyond it, nearly out of the margin.
        let unturned = with_margin(
            VolumeShape::Box {
                size_m: Vec3::splat(2.0),
                heading: 0.0,
            },
            1.0,
        );
        assert!(unturned.weight(Some(AT), corner + Vec3::new(0.5, 0.0, 0.0)) < 0.05);
    }

    #[test]
    fn a_global_volume_weighs_one_everywhere_without_a_position() {
        let volume = Volume::new(VolumeShape::Everywhere);
        assert_eq!(volume.weight(None, Vec3::splat(1e4)), 1.0);
        assert_eq!(
            sphere().weight(None, Vec3::ZERO),
            0.0,
            "a shape needs a place"
        );
    }
}
