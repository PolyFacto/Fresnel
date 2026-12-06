//! The ambient light of a scene: the light that comes from everywhere around it, which lights
//! every sprite, even far from the dynamic lights.

use fresnel_ecs::{Resource, SerialiseMode};
use serde::{Deserialize, Serialize};

/// White, in sRGB.
const WHITE: [u8; 3] = [u8::MAX; 3];

/// The intensity of the default ambient light: an image lit by it alone looks as itself.
const DEFAULT_INTENSITY: f32 = 1.0;

/// The ambient light of a world: the light that comes from the sky above it and from the ground
/// below it, which lights every sprite.
///
/// It is a hemisphere light: a surface facing up is lit by the `sky`, a surface facing down by
/// the `ground`, and a surface in between by a mix of both, following its normal. Metallic and
/// smooth surfaces reflect it, so that they do not look black away from the dynamic lights, and
/// the ambient occlusion of the ORM map of a sprite darkens it, and only it.
///
/// A world without an ambient light is lit by [`AmbientLight::default`], white and of intensity
/// `1.0`: a sprite without a normal map nor an ORM map looks almost as its image.
///
/// It is part of the presentation: snapshots leave it out. The formats of the ECS hold it under
/// the name `ambient_light`; in a scene, the fields left out take their default values:
///
/// ```ron
/// "ambient_light": (sky: (190, 210, 255), ground: (90, 75, 60), intensity: 0.6),
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AmbientLight {
    /// The colour of the light that comes from above, in sRGB, as in an image.
    pub sky: [u8; 3],
    /// The colour of the light that comes from below, in sRGB, as in an image.
    pub ground: [u8; 3],
    /// How bright the light is: it multiplies the linear values of both colours. `1.0` by
    /// default; `0.0` turns the ambient light off, and a value above `1.0` makes it brighter
    /// than white.
    pub intensity: f32,
}

impl Default for AmbientLight {
    /// The ambient light of a world without one: white from everywhere, of intensity `1.0`.
    fn default() -> Self {
        Self::uniform(WHITE, DEFAULT_INTENSITY)
    }
}

impl Resource for AmbientLight {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("ambient_light");
}

impl AmbientLight {
    /// An ambient light of `sky` from above and `ground` from below, both in sRGB, of
    /// `intensity`.
    #[must_use]
    pub fn new(sky: [u8; 3], ground: [u8; 3], intensity: f32) -> Self {
        Self {
            sky,
            ground,
            intensity,
        }
    }

    /// An ambient light of the same `color`, in sRGB, from every direction, of `intensity`.
    #[must_use]
    pub fn uniform(color: [u8; 3], intensity: f32) -> Self {
        Self::new(color, color, intensity)
    }
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::{TypeRegistry, World};

    use super::*;

    fn types() -> TypeRegistry {
        let mut types = TypeRegistry::new();
        types.register_resource::<AmbientLight>();
        types
    }

    #[test]
    fn the_default_ambient_light_is_white() {
        let ambient = AmbientLight::default();
        assert_eq!(ambient.sky, [255; 3]);
        assert_eq!(ambient.ground, [255; 3]);
        assert_eq!(ambient.intensity, 1.0);
    }

    #[test]
    fn ambient_lights_go_through_both_formats() {
        let ambient = AmbientLight::new([190, 210, 255], [90, 75, 60], 0.6);
        let mut world = World::new();
        world.insert_resource(ambient);

        let text = world.to_text().unwrap();
        assert!(text.contains(r#""ambient_light": ("#), "{text}");
        let mut copy = World::new();
        copy.read_text(&text, &types()).unwrap();
        assert_eq!(copy.resource::<AmbientLight>(), Some(&ambient));

        let bytes = world.to_binary().unwrap();
        let mut copy = World::new();
        copy.read_binary(&bytes, &types()).unwrap();
        assert_eq!(copy.resource::<AmbientLight>(), Some(&ambient));
    }

    #[test]
    fn the_fields_left_out_of_a_scene_take_their_defaults() {
        let text = r#"(resources: { "ambient_light": (sky: (10, 20, 30)) })"#;
        let mut world = World::new();
        world.read_text(text, &types()).unwrap();
        assert_eq!(
            world.resource::<AmbientLight>(),
            Some(&AmbientLight::new([10, 20, 30], [255; 3], 1.0))
        );
    }
}
