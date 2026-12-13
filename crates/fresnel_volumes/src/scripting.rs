//! Volumes as scripts see them (ADR 0060): the `Volume` component, and the `volumes` library of the presentation's
//! scripts.

use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, World};
use fresnel_script::{
    Arguments, ComponentDescription, Library, LibraryFunction, ScriptComponent, ScriptType,
    ScriptValue,
};

use crate::{Volume, VolumeShape, VolumeWeights};

/// The `volumes` library, which only the presentation's scripts get: the simulation must not depend on the camera.
pub(crate) const VOLUMES_LIBRARY: Library = Library {
    name: "volumes",
    description: "The volumes' weights at the reference point (the camera's target, unless the game chose \
                  another), as of the last frame drawn.",
    types: "",
    functions: &[LibraryFunction {
        name: "weight",
        description: "How much the reference point stands in the volume, from 0 to 1: 1 inside its shape, \
                      fading to 0 across its margin; 0 for an entity that is no volume.",
        signature: "(volume: Entity) -> number",
        call: weight,
    }],
};

/// `volumes.weight(volume)`.
fn weight(world: &mut World, arguments: &Arguments) -> Result<ScriptValue, String> {
    let volume: Entity = arguments.get(0, world)?;
    let weight = world
        .resource::<VolumeWeights>()
        .map_or(0.0, |weights| weights.weight(volume));
    Ok(ScriptValue::Number(f64::from(weight)))
}

/// A shape's name, as scripts give it: `"Box"`, `"Cylinder"`, `"Sphere"` or `"Everywhere"`.
struct ShapeName(&'static str);

impl ScriptType for ShapeName {
    const LUAU_TYPE: &'static str = r#""Box" | "Cylinder" | "Sphere" | "Everywhere""#;

    fn to_script(&self) -> ScriptValue {
        ScriptValue::String(self.0.to_owned())
    }

    fn from_script(value: &ScriptValue, _: &World) -> Option<Self> {
        match value {
            ScriptValue::String(name) => VolumeShape::NAMES
                .into_iter()
                .find(|known| known == name)
                .map(ShapeName),
            _ => None,
        }
    }
}

/// `Volume[crypt].margin_m = 2`; `world.spawn({ Position = p, Volume = { shape = "Sphere", radius_m = 3 } })`
/// places a new one, global unless given its `shape`. Its shape's sizes are fields of their own, `nil` for a
/// shape without them: `size_m` and `heading` (radians) for a box, `radius_m` for a cylinder or a sphere,
/// `height_m` for a cylinder. Changing the `shape` starts the new one at its default size.
impl ScriptComponent for Volume {
    const NAME: &'static str = "Volume";

    fn describe(description: &mut ComponentDescription<Self>) {
        // The shape first: fields given together are set in this order.
        description
            .field("shape", |volume| ShapeName(volume.shape.name()), set_shape)
            .optional_field("size_m", size_m, set_size_m)
            .optional_field("heading", heading, set_heading)
            .optional_field("radius_m", radius_m, set_radius_m)
            .optional_field("height_m", height_m, set_height_m)
            .field(
                "margin_m",
                |volume| volume.margin_m,
                |volume, margin_m| volume.margin_m = margin_m,
            )
            .field(
                "priority",
                |volume| volume.priority,
                |volume, priority| volume.priority = priority,
            )
            .constructed_by(|| Volume::new(VolumeShape::Everywhere));
    }
}

/// Makes the volume's shape the one `name`s, at its default size, unless it is that shape already.
fn set_shape(volume: &mut Volume, name: ShapeName) {
    if volume.shape.name() != name.0 {
        volume.shape = VolumeShape::named(name.0).expect("a shape's name, as read");
    }
}

/// The error of a size the volume's shape lacks.
fn missing(volume: &Volume, field: &str) -> String {
    format!("a {} volume has no `{field}`", volume.shape.name())
}

fn size_m(volume: &Volume) -> Option<Vec3> {
    match volume.shape {
        VolumeShape::Box { size_m, .. } => Some(size_m),
        _ => None,
    }
}

fn set_size_m(volume: &mut Volume, new: Vec3) -> Result<(), String> {
    match &mut volume.shape {
        VolumeShape::Box { size_m, .. } => {
            *size_m = new;
            Ok(())
        }
        _ => Err(missing(volume, "size_m")),
    }
}

fn heading(volume: &Volume) -> Option<f32> {
    match volume.shape {
        VolumeShape::Box { heading, .. } => Some(heading),
        _ => None,
    }
}

fn set_heading(volume: &mut Volume, new: f32) -> Result<(), String> {
    match &mut volume.shape {
        VolumeShape::Box { heading, .. } => {
            *heading = new;
            Ok(())
        }
        _ => Err(missing(volume, "heading")),
    }
}

fn radius_m(volume: &Volume) -> Option<f32> {
    match volume.shape {
        VolumeShape::Cylinder { radius_m, .. } | VolumeShape::Sphere { radius_m } => Some(radius_m),
        _ => None,
    }
}

fn set_radius_m(volume: &mut Volume, new: f32) -> Result<(), String> {
    match &mut volume.shape {
        VolumeShape::Cylinder { radius_m, .. } | VolumeShape::Sphere { radius_m } => {
            *radius_m = new;
            Ok(())
        }
        _ => Err(missing(volume, "radius_m")),
    }
}

fn height_m(volume: &Volume) -> Option<f32> {
    match volume.shape {
        VolumeShape::Cylinder { height_m, .. } => Some(height_m),
        _ => None,
    }
}

fn set_height_m(volume: &mut Volume, new: f32) -> Result<(), String> {
    match &mut volume.shape {
        VolumeShape::Cylinder { height_m, .. } => {
            *height_m = new;
            Ok(())
        }
        _ => Err(missing(volume, "height_m")),
    }
}

#[cfg(test)]
mod tests {
    use fresnel_core::math::Vec3;

    use super::*;

    fn name(text: &str) -> ShapeName {
        ShapeName::from_script(&ScriptValue::String(text.to_owned()), &World::new())
            .expect("a shape's name")
    }

    #[test]
    fn a_shape_s_sizes_are_read_and_written_only_where_it_has_them() {
        let mut volume = Volume::new(VolumeShape::Everywhere);
        set_shape(&mut volume, name("Cylinder"));
        assert_eq!(radius_m(&volume), Some(1.0));
        assert_eq!(size_m(&volume), None);
        set_radius_m(&mut volume, 3.0).expect("a cylinder has a radius");
        set_height_m(&mut volume, 4.0).expect("a cylinder has a height");
        set_shape(&mut volume, name("Cylinder"));
        assert_eq!(
            volume.shape,
            VolumeShape::Cylinder {
                radius_m: 3.0,
                height_m: 4.0
            },
            "the same shape keeps its sizes"
        );
        assert_eq!(
            set_size_m(&mut volume, Vec3::ONE),
            Err("a Cylinder volume has no `size_m`".to_owned())
        );
        set_shape(&mut volume, name("Box"));
        set_heading(&mut volume, 1.0).expect("a box has a heading");
        assert_eq!(heading(&volume), Some(1.0));
        assert!(set_radius_m(&mut volume, 1.0).is_err());
        assert!(
            ShapeName::from_script(&ScriptValue::String("Cube".to_owned()), &World::new())
                .is_none()
        );
    }

    #[test]
    fn scripts_read_the_weight_of_a_volume_at_the_reference_point() {
        let mut world = World::new();
        let inside = world.spawn(());
        let outside = world.spawn(());
        let volume = Volume::new(VolumeShape::Sphere { radius_m: 1.0 });
        let mut weights = VolumeWeights::new();
        weights.weigh(
            Vec3::ZERO,
            [
                (inside, &volume, Some(Vec3::ZERO)),
                (outside, &volume, Some(Vec3::splat(5.0))),
            ],
        );
        world.insert_resource(weights);
        let weight_of = |world: &mut World, entity| {
            weight(
                world,
                &Arguments::new(vec![ScriptValue::Entity(entity)], Vec::new()),
            )
        };
        assert_eq!(weight_of(&mut world, inside), Ok(ScriptValue::Number(1.0)));
        assert_eq!(weight_of(&mut world, outside), Ok(ScriptValue::Number(0.0)));
        assert!(
            weight(
                &mut world,
                &Arguments::new(vec![ScriptValue::Boolean(true)], Vec::new())
            )
            .is_err()
        );
    }
}
