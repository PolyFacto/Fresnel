//! The dynamic lights: entities that light the sprites around them, and that move and change
//! with the game, such as a torch, a lamp or the sun.

use fresnel_ecs::{Component, SerialiseMode};
use fresnel_math::{Vec3, WorldPos};
use serde::{Deserialize, Serialize};

/// White, in sRGB.
const WHITE: [u8; 3] = [u8::MAX; 3];

/// The reach of the default light, in tiles.
const DEFAULT_REACH: f32 = 8.0;

/// The intensity of the default light: a white surface facing it, one tile away, looks white.
const DEFAULT_INTENSITY: f32 = 1.0;

/// The angle from its axis beyond which a spot no longer shines by default, in degrees, as in
/// glTF.
const DEFAULT_OUTER_ANGLE: f32 = 45.0;

/// The direction of the spots and of the directional lights by default: straight down.
const DOWN: Vec3 = Vec3::NEG_Z;

/// The kind of a [`Light`]: how it shines, and how far.
///
/// They are the kinds of light of glTF, Unity, Unreal and Godot. The directions are in world
/// space, need not be of length `1`, and default to straight down; a direction of length `0` is
/// straight down too.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum LightKind {
    /// Shines in every direction from its position, such as a torch or a lamp.
    Point {
        /// How far it shines, in tiles: its light fades to nothing there. `8.0` by default.
        #[serde(default = "default_reach")]
        reach: f32,
    },
    /// Shines in a cone from its position, such as a lantern or a ray of light from a window.
    ///
    /// It shines fully up to `inner_angle` from its axis, then fades to nothing at
    /// `outer_angle`.
    Spot {
        /// How far it shines, in tiles: its light fades to nothing there. `8.0` by default.
        #[serde(default = "default_reach")]
        reach: f32,
        /// The axis of the cone, the direction it shines towards.
        #[serde(default = "down")]
        direction: Vec3,
        /// The angle from the axis inside which it shines fully, in degrees. `0.0` by default.
        #[serde(default)]
        inner_angle: f32,
        /// The angle from the axis beyond which it no longer shines, in degrees, at most
        /// `180.0`. `45.0` by default.
        #[serde(default = "default_outer_angle")]
        outer_angle: f32,
    },
    /// Shines from far away, in one direction, everywhere, such as the sun or the moon: its
    /// position does not matter, and it has no reach.
    Directional {
        /// The direction it shines towards.
        #[serde(default = "down")]
        direction: Vec3,
    },
}

/// A dynamic light: an entity that lights the sprites around it, by the metallic-roughness PBR
/// model, on top of the [`AmbientLight`](crate::AmbientLight).
///
/// Its [`kind`](Self::kind) says how it shines: from a point, in a cone, or from far away in one
/// direction (see [`LightKind`]). A point light and a spot fade with the square of the distance,
/// as real lights do: a white surface facing a light of intensity `1.0` one tile away looks
/// white, a quarter as bright two tiles away. Their light then fades smoothly to nothing at
/// their reach. A directional light of intensity `1.0` makes a white surface facing it look
/// white, everywhere. The ambient occlusion of the ORM maps does not darken the dynamic lights.
///
/// It casts shadows, unless [`shadows`](Self::shadows) is turned off: the pixels that an opaque
/// pixel of the screen hides from it are in its shadow. They are computed in screen space, from
/// the depth buffer: only what is on the screen casts shadows, and only as far as 4 tiles from
/// it.
///
/// It shines from its [`position`](Self::position), moved by its [`offset`](Self::offset): the
/// game loop of `fresnel_engine` copies the
/// [`Position`](fresnel_spatial::Position) of its entity into the position each frame, as it
/// does into the placement of a [`Sprite`](crate::Sprite), and the offset places the light
/// against the entity, such as a torch in the hand of a character. Like the sprite, the light is
/// part of the presentation, written once per frame, and snapshots leave it out.
///
/// In a world that holds a [`SpatialIndex`](fresnel_spatial::SpatialIndex), the renderer finds
/// the point lights and the spots that reach the screen through it, even those whose position is
/// out of the screen: such a light is drawn only when its entity has a `Position`, and only if it
/// reaches at most [`RenderConfig::light_reach`](crate::RenderConfig::light_reach) from the
/// point of the ground under its position. The directional lights shine everywhere, and are
/// always drawn.
///
/// The formats of the ECS hold it under the name `light`; in a scene, the fields left out take
/// their default values, those of [`Light::default`], and the position is the origin of the
/// world, until the engine copies the `Position` into it:
///
/// ```ron
/// "light": (
///     kind: Point(reach: 6.0),
///     color: (255, 170, 90),
///     intensity: 2.5,
///     offset: (0.0, 0.0, 1.5),
///     shadows: false,
/// ),
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Light {
    /// How it shines, and how far. A point light of reach `8.0` by default.
    pub kind: LightKind,
    /// The colour of its light, in sRGB, as in an image. White by default.
    pub color: [u8; 3],
    /// How bright it is: it multiplies the linear values of its colour. `1.0` by default; `0.0`
    /// turns it off. A negative intensity, or one that is not a number, turns it off too.
    pub intensity: f32,
    /// How far from its position it shines from, in world units. None by default.
    pub offset: Vec3,
    /// Whether it casts shadows. `true` by default.
    pub shadows: bool,
    /// Where its entity is drawn in the world: the engine copies the `Position` of the entity
    /// into it each frame.
    pub position: WorldPos,
}

impl Default for Light {
    /// A white point light of intensity `1.0` and of reach `8.0`, at the origin of the world,
    /// casting shadows.
    fn default() -> Self {
        Self::point(WHITE, DEFAULT_INTENSITY, DEFAULT_REACH)
    }
}

impl Component for Light {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("light");
}

impl Light {
    /// A point light of `color`, in sRGB, and of `intensity`, which shines up to `reach` tiles
    /// in every direction.
    #[must_use]
    pub fn point(color: [u8; 3], intensity: f32, reach: f32) -> Self {
        Self::new(LightKind::Point { reach }, color, intensity)
    }

    /// A spot of `color`, in sRGB, and of `intensity`, which shines up to `reach` tiles towards
    /// `direction`, fully up to `inner_angle` from it and not beyond `outer_angle`, in degrees.
    #[must_use]
    pub fn spot(
        color: [u8; 3],
        intensity: f32,
        reach: f32,
        direction: Vec3,
        inner_angle: f32,
        outer_angle: f32,
    ) -> Self {
        let kind = LightKind::Spot {
            reach,
            direction,
            inner_angle,
            outer_angle,
        };
        Self::new(kind, color, intensity)
    }

    /// A directional light of `color`, in sRGB, and of `intensity`, which shines towards
    /// `direction` everywhere.
    #[must_use]
    pub fn directional(color: [u8; 3], intensity: f32, direction: Vec3) -> Self {
        Self::new(LightKind::Directional { direction }, color, intensity)
    }

    /// The same light, shining from `offset` away from its position.
    #[must_use]
    pub fn with_offset(self, offset: Vec3) -> Self {
        Self { offset, ..self }
    }

    /// The same light, casting shadows if `shadows`.
    #[must_use]
    pub fn with_shadows(self, shadows: bool) -> Self {
        Self { shadows, ..self }
    }

    /// The same light, its entity drawn at `position`.
    #[must_use]
    pub fn with_position(self, position: impl Into<WorldPos>) -> Self {
        Self {
            position: position.into(),
            ..self
        }
    }

    /// The world position it shines from: its position, moved by its offset.
    #[must_use]
    pub fn source(&self) -> WorldPos {
        self.position + self.offset
    }

    /// A light of `kind`, `color` and `intensity`, at the origin of the world, without offset,
    /// casting shadows.
    fn new(kind: LightKind, color: [u8; 3], intensity: f32) -> Self {
        Self {
            kind,
            color,
            intensity,
            offset: Vec3::ZERO,
            shadows: true,
            position: WorldPos::ZERO,
        }
    }
}

fn default_reach() -> f32 {
    DEFAULT_REACH
}

fn down() -> Vec3 {
    DOWN
}

fn default_outer_angle() -> f32 {
    DEFAULT_OUTER_ANGLE
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::{TypeRegistry, World};

    use super::*;

    fn types() -> TypeRegistry {
        let mut types = TypeRegistry::new();
        types.register_component::<Light>();
        types
    }

    /// The light of the only entity of `world`.
    fn only_light(world: &mut World) -> Light {
        let lights: Vec<Light> = world.query::<&Light>().copied().collect();
        let [light] = lights[..] else {
            panic!("one light is read, not {}", lights.len());
        };
        light
    }

    #[test]
    fn the_default_light_is_a_white_point_light() {
        let light = Light::default();
        assert_eq!(light.kind, LightKind::Point { reach: 8.0 });
        assert_eq!(light.color, [255; 3]);
        assert_eq!(light.intensity, 1.0);
        assert_eq!(light.offset, Vec3::ZERO);
        assert!(light.shadows);
        assert_eq!(light.position, WorldPos::ZERO);
    }

    #[test]
    fn a_light_shines_from_its_position_moved_by_its_offset() {
        let light = Light::default()
            .with_position(WorldPos::new(2.0, 3.0, 0.0))
            .with_offset(Vec3::new(0.0, 0.5, 1.5));
        assert_eq!(light.source(), WorldPos::new(2.0, 3.5, 1.5));
    }

    #[test]
    fn lights_go_through_both_formats() {
        let lights = [
            Light::point([255, 170, 90], 2.5, 6.0).with_offset(Vec3::new(0.0, 0.0, 1.5)),
            Light::spot(
                [200, 220, 255],
                4.0,
                10.0,
                Vec3::new(1.0, 0.0, -1.0),
                20.0,
                35.0,
            )
            .with_position(WorldPos::new(4.0, 5.0, 2.0)),
            Light::directional([255, 240, 220], 0.8, Vec3::new(1.0, 1.0, -2.0)).with_shadows(false),
        ];
        for light in lights {
            let mut world = World::new();
            world.spawn(light);

            let text = world.to_text().unwrap();
            assert!(text.contains(r#""light": ("#), "{text}");
            let mut copy = World::new();
            copy.read_text(&text, &types()).unwrap();
            assert_eq!(only_light(&mut copy), light, "{text}");

            let bytes = world.to_binary().unwrap();
            let mut copy = World::new();
            copy.read_binary(&bytes, &types()).unwrap();
            assert_eq!(only_light(&mut copy), light);
        }
    }

    #[test]
    fn the_fields_left_out_of_a_scene_take_their_defaults() {
        let text =
            r#"(entities: { 0: { "light": (kind: Spot(reach: 5.0), color: (10, 20, 30)) } })"#;
        let mut world = World::new();
        world.read_text(text, &types()).unwrap();
        let spot = LightKind::Spot {
            reach: 5.0,
            direction: Vec3::NEG_Z,
            inner_angle: 0.0,
            outer_angle: 45.0,
        };
        assert_eq!(only_light(&mut world), Light::new(spot, [10, 20, 30], 1.0));

        let text = r#"(entities: { 0: { "light": (kind: Directional()) } })"#;
        let mut world = World::new();
        world.read_text(text, &types()).unwrap();
        assert_eq!(
            only_light(&mut world).kind,
            LightKind::Directional {
                direction: Vec3::NEG_Z
            }
        );
    }

    #[test]
    fn snapshots_leave_the_lights_out() {
        let mut world = World::new();
        let entity = world.spawn(Light::default());
        let snapshot = world.snapshot();
        world.get_mut::<Light>(entity).unwrap().intensity = 3.0;
        world.restore(&snapshot);
        assert_eq!(
            world.get::<Light>(entity).map(|light| light.intensity),
            Some(3.0)
        );
    }
}
