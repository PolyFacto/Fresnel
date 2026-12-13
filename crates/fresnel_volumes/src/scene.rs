//! Volumes in scene files (ADR 0040): units in their names, the box's heading in degrees, a margin and a priority
//! of 0 left out.

use fresnel_assets::{
    SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext, saved_degrees,
};
use fresnel_core::math::Vec3;
use serde::{Deserialize, Serialize};

use crate::{Volume, VolumeShape};

/// A [`Volume`] as scene files write it: `Volume: (shape: Box(size_m: (6.0, 4.0, 3.0), heading_deg: 30.0),
/// margin_m: 1.0, priority: 1)`, with `margin_m` and `priority` when they are not 0. A global volume,
/// `Volume: (shape: Everywhere)`, needs no `Position`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedVolume {
    shape: SavedVolumeShape,
    #[serde(default)]
    margin_m: f32,
    #[serde(default)]
    priority: i32,
}

/// A [`VolumeShape`] as scene files write it: `Box(size_m: (6.0, 4.0, 3.0), heading_deg: 30.0)` (the heading
/// left out when 0), `Cylinder(radius_m: 2.0, height_m: 3.0)`, `Sphere(radius_m: 2.0)` or `Everywhere`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum SavedVolumeShape {
    /// [`VolumeShape::Box`], its heading in degrees.
    Box {
        /// In meters.
        size_m: Vec3,
        /// In degrees, as a compass seen from above.
        #[serde(default)]
        heading_deg: f32,
    },
    /// [`VolumeShape::Cylinder`].
    Cylinder {
        /// In meters.
        radius_m: f32,
        /// In meters.
        height_m: f32,
    },
    /// [`VolumeShape::Sphere`].
    Sphere {
        /// In meters.
        radius_m: f32,
    },
    /// [`VolumeShape::Everywhere`].
    Everywhere,
}

impl From<SavedVolume> for Volume {
    fn from(saved: SavedVolume) -> Self {
        Self {
            shape: match saved.shape {
                SavedVolumeShape::Box {
                    size_m,
                    heading_deg,
                } => VolumeShape::Box {
                    size_m,
                    heading: heading_deg.to_radians(),
                },
                SavedVolumeShape::Cylinder { radius_m, height_m } => {
                    VolumeShape::Cylinder { radius_m, height_m }
                }
                SavedVolumeShape::Sphere { radius_m } => VolumeShape::Sphere { radius_m },
                SavedVolumeShape::Everywhere => VolumeShape::Everywhere,
            },
            margin_m: saved.margin_m,
            priority: saved.priority,
        }
    }
}

impl From<&Volume> for SavedVolume {
    fn from(volume: &Volume) -> Self {
        Self {
            shape: match volume.shape {
                VolumeShape::Box { size_m, heading } => SavedVolumeShape::Box {
                    size_m,
                    heading_deg: saved_degrees(heading),
                },
                VolumeShape::Cylinder { radius_m, height_m } => {
                    SavedVolumeShape::Cylinder { radius_m, height_m }
                }
                VolumeShape::Sphere { radius_m } => SavedVolumeShape::Sphere { radius_m },
                VolumeShape::Everywhere => SavedVolumeShape::Everywhere,
            },
            margin_m: volume.margin_m,
            priority: volume.priority,
        }
    }
}

impl SceneComponent for Volume {
    const NAME: &'static str = "Volume";
    type Saved = SavedVolume;

    fn from_saved(saved: SavedVolume, _context: &mut SceneLoadContext<'_>) -> Self {
        saved.into()
    }

    fn to_saved(&self, _context: &SceneSaveContext<'_>) -> Result<SavedVolume, SaveProblem> {
        Ok(self.into())
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_6;

    use super::*;

    fn read(text: &str) -> Volume {
        ron::from_str::<SavedVolume>(text)
            .expect("a valid volume")
            .into()
    }

    #[test]
    fn a_volume_is_read_and_written_back_as_the_file_holds_it() {
        let text = "(shape:Box(size_m:(6.0,4.0,3.0),heading_deg:30.0),margin_m:1.0,priority:1)";
        let volume = read(text);
        let VolumeShape::Box { heading, .. } = volume.shape else {
            panic!("a box: {volume:?}");
        };
        assert!((heading - FRAC_PI_6).abs() < 1e-6, "{heading}");
        assert_eq!((volume.margin_m, volume.priority), (1.0, 1));
        assert_eq!(
            ron::to_string(&SavedVolume::from(&volume)).expect("a volume can be written"),
            text
        );
    }

    #[test]
    fn a_margin_and_a_priority_left_out_are_zero() {
        assert_eq!(
            read("(shape: Everywhere)"),
            Volume::new(VolumeShape::Everywhere)
        );
        assert_eq!(
            read("(shape: Cylinder(radius_m: 2.0, height_m: 3.0))"),
            Volume::new(VolumeShape::Cylinder {
                radius_m: 2.0,
                height_m: 3.0
            })
        );
        assert!(ron::from_str::<SavedVolume>("(shape: Sphere(radius: 2.0))").is_err());
    }
}
