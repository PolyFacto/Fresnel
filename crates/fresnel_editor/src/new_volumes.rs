//! The volumes the menus make (New volume, ADR 0080): a new entity holding a volume of a room's size, standing on the
//! grid's plane at the scene view's center, with a margin to fade its mood in, and a look and a fog naming nothing
//! yet, for the inspector to tick what the place changes. A global volume stands nowhere: the scene's look.

use fresnel_assets::{BlankForm, SceneComponent, SceneRegistry, SceneValue};
use fresnel_core::math::Vec3;
use fresnel_render::{Fog, PostProcess};
use fresnel_volumes::{SavedVolume, Volume, VolumeShape};

use crate::history::Components;

/// A new box's size, in meters: a small room.
const BOX_SIZE_M: Vec3 = Vec3::new(4.0, 4.0, 3.0);
/// A new cylinder's radius and height, in meters: a pit, a clearing.
const CYLINDER_RADIUS_M: f32 = 2.0;
const CYLINDER_HEIGHT_M: f32 = 3.0;
/// A new sphere's radius, in meters: a glow around a lantern.
const SPHERE_RADIUS_M: f32 = 2.0;
/// A new volume's blend margin, in meters: its mood starts a meter before its walls.
const MARGIN_M: f32 = 1.0;

/// A kind of volume the menus make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NewVolume {
    Box,
    Cylinder,
    Sphere,
    Global,
}

impl NewVolume {
    /// Every kind, in the menus' order.
    pub(crate) const ALL: [Self; 4] = [Self::Box, Self::Cylinder, Self::Sphere, Self::Global];

    /// Its entry in the menus.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Box => "Box",
            Self::Cylinder => "Cylinder",
            Self::Sphere => "Sphere",
            Self::Global => "Global",
        }
    }

    /// Its shape.
    fn shape(self) -> VolumeShape {
        match self {
            Self::Box => VolumeShape::Box {
                size_m: BOX_SIZE_M,
                heading: 0.0,
            },
            Self::Cylinder => VolumeShape::Cylinder {
                radius_m: CYLINDER_RADIUS_M,
                height_m: CYLINDER_HEIGHT_M,
            },
            Self::Sphere => VolumeShape::Sphere {
                radius_m: SPHERE_RADIUS_M,
            },
            Self::Global => VolumeShape::Everywhere,
        }
    }

    /// How far above the ground its center stands, so that it stands on the ground; `None` for a global volume,
    /// which stands nowhere.
    pub(crate) fn rise_m(self) -> Option<f32> {
        match self.shape() {
            VolumeShape::Box { size_m, .. } => Some(size_m.z / 2.0),
            VolumeShape::Cylinder { height_m, .. } => Some(height_m / 2.0),
            VolumeShape::Sphere { radius_m } => Some(radius_m),
            VolumeShape::Everywhere => None,
        }
    }

    /// Its components, by name, with their saved forms, as `registry` makes them: the volume, then a look and a fog
    /// naming nothing.
    ///
    /// # Errors
    ///
    /// Why they cannot be made: the game registered no look or no fog.
    pub(crate) fn components(self, registry: &SceneRegistry) -> Result<Components, String> {
        let margin_m = match self {
            Self::Global => 0.0,
            Self::Box | Self::Cylinder | Self::Sphere => MARGIN_M,
        };
        let volume = Volume {
            margin_m,
            ..Volume::new(self.shape())
        };
        let mut components = vec![(Volume::NAME, SceneValue::of(&SavedVolume::from(&volume))?)];
        for name in [PostProcess::NAME, Fog::NAME] {
            let blank = registry
                .blank(name, BlankForm::Empty)
                .ok_or_else(|| format!("the game registered no `{name}`"))??;
            components.push((name, blank));
        }
        Ok(components)
    }
}

#[cfg(test)]
mod tests {
    use crate::volume_values::volume_of;

    use super::*;

    #[test]
    fn a_new_volume_stands_on_the_ground_with_a_margin_and_names_nothing_yet() {
        let mut registry = SceneRegistry::new();
        registry.register::<PostProcess>().register::<Fog>();
        for kind in NewVolume::ALL {
            let components = kind.components(&registry).expect("registered");
            let names: Vec<_> = components.iter().map(|(name, _)| *name).collect();
            assert_eq!(names, [Volume::NAME, PostProcess::NAME, Fog::NAME]);
            let volume = volume_of(&components[0].1).expect("a volume");
            assert_eq!(volume.shape, kind.shape());
            assert_eq!(volume.margin_m > 0.0, kind.rise_m().is_some(), "{kind:?}");
        }
        assert_eq!(NewVolume::Box.rise_m(), Some(1.5));
        assert!(NewVolume::Box.components(&SceneRegistry::new()).is_err());
    }
}
