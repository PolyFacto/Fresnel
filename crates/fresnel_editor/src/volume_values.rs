//! Volumes through their saved forms (ADR 0080): where a shape's sizes, a box's heading and the margin lie, and the
//! volume a saved form describes. What the gizmos read and change, and turning turns.

use fresnel_assets::{SceneValue, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_volumes::{Volume, VolumeShape};

use crate::saved_values::number_at;

/// The field of a volume's saved form holding its shape.
const SHAPE: ValueStep = ValueStep::Field("shape");
/// Where a box's heading lies in a volume's saved form, in degrees.
pub(crate) const BOX_HEADING: [ValueStep; 2] = [SHAPE, ValueStep::Field("heading_deg")];
/// Where a cylinder's or a sphere's radius lies in a volume's saved form, in meters.
pub(crate) const RADIUS: [ValueStep; 2] = [SHAPE, ValueStep::Field("radius_m")];
/// Where a cylinder's height lies in a volume's saved form, in meters.
pub(crate) const HEIGHT: [ValueStep; 2] = [SHAPE, ValueStep::Field("height_m")];
/// Where the blend margin lies in a volume's saved form, in meters.
pub(crate) const MARGIN: [ValueStep; 1] = [ValueStep::Field("margin_m")];

/// Where a box's size along its own axis of index `axis` (x, y, z) lies in a volume's saved form, in meters.
pub(crate) fn box_size(axis: usize) -> [ValueStep; 3] {
    [SHAPE, ValueStep::Field("size_m"), ValueStep::Element(axis)]
}

/// The volume `value`, a volume's saved form, describes; `None` if it is not one.
pub(crate) fn volume_of(value: &SceneValue) -> Option<Volume> {
    // The sizes gizmos change are `f32`.
    let number = |path: &[ValueStep]| number_at(value, path).map(|number| number as f32);
    let Some(SceneValue::Variant { variant, .. }) = value.at(&[SHAPE]) else {
        return None;
    };
    let shape = match *variant {
        "Box" => {
            let size = |axis| number(&box_size(axis));
            VolumeShape::Box {
                size_m: Vec3::new(size(0)?, size(1)?, size(2)?),
                heading: number(&BOX_HEADING)?.to_radians(),
            }
        }
        "Cylinder" => VolumeShape::Cylinder {
            radius_m: number(&RADIUS)?,
            height_m: number(&HEIGHT)?,
        },
        "Sphere" => VolumeShape::Sphere {
            radius_m: number(&RADIUS)?,
        },
        "Everywhere" => VolumeShape::Everywhere,
        _ => return None,
    };
    Some(Volume {
        margin_m: number(&MARGIN)?,
        ..Volume::new(shape)
    })
}

#[cfg(test)]
mod tests {
    use fresnel_volumes::SavedVolume;

    use super::*;

    #[test]
    fn every_shape_is_read_back_from_its_saved_form() {
        let shapes = VolumeShape::NAMES.map(|name| VolumeShape::named(name).expect("a shape"));
        for shape in shapes {
            let volume = Volume {
                margin_m: 1.5,
                ..Volume::new(shape)
            };
            let value = SceneValue::of(&SavedVolume::from(&volume)).expect("captured");
            let read = volume_of(&value).expect("a volume");
            assert_eq!(read.shape.name(), shape.name());
            assert_eq!(read.margin_m, 1.5);
        }
        let turned = Volume::new(VolumeShape::Box {
            size_m: Vec3::new(6.0, 4.0, 3.0),
            heading: 30_f32.to_radians(),
        });
        let value = SceneValue::of(&SavedVolume::from(&turned)).expect("captured");
        let Some(VolumeShape::Box { size_m, heading }) = volume_of(&value).map(|read| read.shape)
        else {
            panic!("a box");
        };
        assert_eq!(size_m, Vec3::new(6.0, 4.0, 3.0));
        assert!((heading - 30_f32.to_radians()).abs() < 1e-5, "{heading}");
    }
}
