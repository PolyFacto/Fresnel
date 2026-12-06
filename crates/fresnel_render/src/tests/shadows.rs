//! Tests that draw a floor and a wall standing on it, lit by dynamic lights, and read back the
//! shadow of the wall on the floor, on the software adapter of the system.
//!
//! The wall is upright, two tiles wide on the screen and two units tall: its image of 32×16
//! pixels stands on the ground at the origin, from (16, 0) to (48, 16) on the target. A light
//! that shines towards `+y` and down casts its shadow towards `+y`, down and to the left on the
//! screen: the point of the floor one tile along `+y` from the wall, at (24, 20), is in it.

use fresnel_math::Vec3;

use super::*;
use crate::test_support::Pixels;
use crate::{AmbientLight, Light};

/// No ambient light: only the dynamic lights show, and the shadows are black.
const DARK: AmbientLight = AmbientLight {
    sky: [255; 3],
    ground: [255; 3],
    intensity: 0.0,
};

const WHITE: [u8; 4] = [255, 255, 255, 255];
const HALF_WHITE: [u8; 4] = [255, 255, 255, 128];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const GREY: [u8; 4] = [128, 128, 128, 255];

/// The world position of the wall: its centre one unit above the origin.
const WALL: WorldPos = WorldPos::new(0.0, 0.0, 1.0);
/// The point of the floor one tile along `+y` from the foot of the wall, and its pixel with the
/// camera at the origin.
const IN_THE_SHADOW: WorldPos = WorldPos::new(0.0, 1.0, 0.0);
const IN_THE_SHADOW_PX: (u32, u32) = (24, 20);
/// The pixel of the point of the floor two tiles along `+x` and one along `-y` from the foot of
/// the wall, with the camera at the origin: nothing hides it from the lights.
const IN_THE_OPEN_PX: (u32, u32) = (56, 20);

/// The sun, which shines towards `+y` and down, at 45 degrees.
fn sun() -> Light {
    Light::directional([255; 3], 1.0, Vec3::new(0.0, 1.0, -1.0))
}

/// A lamp above and behind the wall, which lights the floor in front of it over it.
fn lamp() -> Light {
    Light::point([255; 3], 8.0, 12.0).with_position(WorldPos::new(0.0, -2.0, 2.0))
}

/// The assets of the tests: a floor of `floor` that covers twice the target, a grey wall and a
/// semi-transparent white pane of glass.
struct Scene {
    assets: TestAssets,
    floor: Handle<Image>,
    wall: Handle<Image>,
}

impl Scene {
    fn new(floor: [u8; 4]) -> Self {
        let mut assets = TestAssets::new();
        assets.write("floor.png", REFERENCE.0 * 2, REFERENCE.1 * 2, floor);
        assets.write("wall.png", 32, 16, GREY);
        assets.write("glass.png", 4, 4, HALF_WHITE);
        let floor = assets.load("floor.png");
        let wall = assets.load("wall.png");
        Self {
            assets,
            floor,
            wall,
        }
    }

    /// The floor, lying on the ground under the origin.
    fn floor(&self) -> Sprite {
        Sprite::new(self.floor, WorldPos::ZERO).with_orientation(Orientation::Flat)
    }

    /// The wall, standing on the ground at the origin.
    fn wall(&self) -> Sprite {
        Sprite::new(self.wall, WALL)
    }

    /// The wall, with an even depth map that adds `tiles` of depth to each of its pixels.
    fn wall_with_depth(&mut self, tiles: f32) -> Sprite {
        let name = format!("wall_depth_{tiles}.png");
        self.assets.write_even_depth_map(&name, 32, 16, tiles);
        let depth_map = self.assets.load_depth_map(&name);
        self.wall().with_depth_map(depth_map)
    }

    /// A small pane of semi-transparent white glass lying just above the floor at `at`.
    fn glass(&mut self, at: WorldPos) -> Sprite {
        let glass = self.assets.load("glass.png");
        Sprite::new(glass, at + Vec3::new(0.0, 0.0, 0.01)).with_orientation(Orientation::Flat)
    }

    /// Draws `sprites`, lit by `light` alone, through a camera at `camera`.
    fn draw(
        &self,
        camera: WorldPos,
        light: Light,
        sprites: impl IntoIterator<Item = Sprite>,
    ) -> Pixels {
        let gpu = Gpu::shared();
        let mut frame = gpu.frame(config());
        let mut world = world(camera);
        world.insert_resource(DARK);
        world.spawn(light);
        for sprite in sprites {
            world.spawn(sprite);
        }
        gpu.draw(&mut frame, &mut world, &self.assets.assets, REFERENCE)
            .exact()
    }
}

/// How bright `pixel` is: the sum of the linear values of its channels.
fn brightness(pixel: [u8; 4]) -> f64 {
    pixel[..3]
        .iter()
        .map(|&channel| srgb_to_linear(channel))
        .sum()
}

/// Checks that `shadow`, a pixel in a shadow, gets a tenth at most of the light of `lit`, the
/// same pixel lit, which is bright: the tonemapping keeps it, and the softening of the shadows
/// lets a little light through.
fn assert_in_shadow(shadow: [u8; 4], lit: [u8; 4], what: &str) {
    assert!(brightness(lit) > 0.5, "{what}: lit {lit:?}");
    assert!(
        brightness(shadow) < brightness(lit) / 10.0,
        "{what}: {shadow:?}, lit {lit:?}"
    );
}

#[test]
fn the_floor_behind_the_wall_is_in_its_shadow() {
    let scene = Scene::new(WHITE);
    for light in [sun(), lamp()] {
        let shadowed = scene.draw(WorldPos::ZERO, light, [scene.floor(), scene.wall()]);
        let unshadowed = scene.draw(
            WorldPos::ZERO,
            light.with_shadows(false),
            [scene.floor(), scene.wall()],
        );
        let (x, y) = IN_THE_SHADOW_PX;
        assert_in_shadow(
            shadowed.at(x, y),
            unshadowed.at(x, y),
            &format!("{light:?}"),
        );
        // Out of the shadow, the floor is lit as if the light cast none: it does not shadow
        // itself.
        let (x, y) = IN_THE_OPEN_PX;
        assert_eq!(shadowed.at(x, y), unshadowed.at(x, y), "{light:?}");
        for y in (20..REFERENCE.1).step_by(3) {
            for x in (52..REFERENCE.0).step_by(3) {
                assert_eq!(
                    shadowed.at(x, y),
                    unshadowed.at(x, y),
                    "{light:?} ({x}, {y})"
                );
            }
        }
    }
}

#[test]
fn a_light_set_not_to_cast_shadows_lights_what_is_behind_the_wall() {
    let scene = Scene::new(WHITE);
    let light = sun().with_shadows(false);
    let pixels = scene.draw(WorldPos::ZERO, light, [scene.floor(), scene.wall()]);
    let (x, y) = IN_THE_SHADOW_PX;
    let (open_x, open_y) = IN_THE_OPEN_PX;
    // The sun lights the flat floor alike everywhere.
    assert_eq!(pixels.at(x, y), pixels.at(open_x, open_y));
}

#[test]
fn the_shadows_meet_the_depths_of_the_depth_maps() {
    let mut scene = Scene::new(WHITE);
    let (x, y) = IN_THE_SHADOW_PX;
    let even = scene.wall_with_depth(0.0);
    let flat = scene.draw(WorldPos::ZERO, sun(), [scene.floor(), even]);
    let lit = scene.draw(WorldPos::ZERO, sun().with_shadows(false), [scene.floor()]);
    assert_in_shadow(flat.at(x, y), lit.at(x, y), "even depth map");
    // Brought two tiles towards the camera by its depth map, the wall is further in front of the
    // ray than a surface is thick: the ray passes behind it, and the floor is lit.
    let forward = scene.wall_with_depth(2.0);
    let pulled = scene.draw(WorldPos::ZERO, sun(), [scene.floor(), forward]);
    assert_eq!(pulled.at(x, y), lit.at(x, y));
}

#[test]
fn only_what_is_on_the_screen_casts_shadows() {
    let scene = Scene::new(WHITE);
    let projection = config().projection;
    // The camera moved down the screen by 2.25 tiles along both axes: the foot of the wall is 2
    // pixels above the top of the target, and the wall out of it, but the point of the floor in
    // its shadow is on the target, 2 pixels below its top.
    let camera = WorldPos::new(2.25, 2.25, 0.0);
    let pixel_of = |camera: WorldPos| {
        let offset = projection.to_screen(IN_THE_SHADOW).0 - projection.to_screen(camera).0;
        let pixel = offset + Vec2::new(32.0, 16.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the pixel is on the small target"
        )]
        let pixel = (pixel.x as u32, pixel.y as u32);
        pixel
    };
    let (x, y) = pixel_of(WorldPos::ZERO);
    assert_eq!((x, y), IN_THE_SHADOW_PX);
    let seen = scene.draw(WorldPos::ZERO, sun(), [scene.floor(), scene.wall()]);
    let lit = scene.draw(WorldPos::ZERO, sun().with_shadows(false), [scene.floor()]);
    assert_in_shadow(seen.at(x, y), lit.at(x, y), "the wall on the screen");

    let (x, y) = pixel_of(camera);
    assert_eq!((x, y), (24, 2));
    let unseen = scene.draw(camera, sun(), [scene.floor(), scene.wall()]);
    let lit = scene.draw(camera, sun().with_shadows(false), [scene.floor()]);
    assert_eq!(unseen.at(x, y), lit.at(x, y));
}

#[test]
fn the_semi_transparent_pixels_are_in_the_shadows_of_the_opaque_ones() {
    // A black floor, which sends back no light: only the glass shows.
    let mut scene = Scene::new(BLACK);
    let glass = scene.glass(IN_THE_SHADOW);
    let sprites = [scene.floor(), scene.wall(), glass];
    let shadowed = scene.draw(WorldPos::ZERO, sun(), sprites);
    let unshadowed = scene.draw(WorldPos::ZERO, sun().with_shadows(false), sprites);
    let (x, y) = IN_THE_SHADOW_PX;
    assert_in_shadow(shadowed.at(x, y), unshadowed.at(x, y), "glass");
}
