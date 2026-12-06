//! Tests that draw a polished floor and an upright wall standing on it, and read back what the
//! floor reflects, on the software adapter of the system.
//!
//! With the projection of the tests, a mirror lying on the ground reflects up the screen, about 9
//! pixels and 0.4 tile of depth further back per tile of its ray: the floor just under the foot of
//! the wall reflects the wall.

use super::lighting::{decode, lit, rgb};
use super::*;
use crate::material::world_up;
use crate::test_support::Pixels;
use fresnel_math::Vec3;

use crate::{AmbientLight, normal_map_texel};

/// A white floor.
const WHITE: [u8; 4] = [255, 255, 255, 255];
/// The ORM of a polished metal: no occlusion, no roughness, fully metallic.
const POLISHED_METAL: [u8; 3] = [255, 0, 255];
/// The ORM of a metal smooth enough to reflect what its rays meet, blurred.
const SATIN_METAL: [u8; 3] = [255, 90, 255];
/// The ORM of a rough metal, which reflects only the ambient light.
const ROUGH_METAL: [u8; 3] = [255, 255, 255];

/// The world position of the wall: one tile back along both axes, its centre half a unit above
/// the ground, so that its image of 8×8 pixels stands on the ground, from (28, 0) to (36, 8) on
/// the target.
const WALL: WorldPos = WorldPos::new(-1.0, -1.0, 0.5);
/// A pixel of the floor just under the foot of the wall, whose ray meets the wall.
const UNDER_THE_WALL: (u32, u32) = (32, 12);

/// Assets with a white floor that covers the target, its ORM maps, and a red wall.
struct Scene {
    assets: TestAssets,
    floor: Handle<Image>,
    wall: Handle<Image>,
}

impl Scene {
    fn new() -> Self {
        let mut assets = TestAssets::new();
        assets.write("floor.png", REFERENCE.0, REFERENCE.1, WHITE);
        assets.write("wall.png", 8, 8, RED);
        let orms = [
            ("polished", POLISHED_METAL),
            ("satin", SATIN_METAL),
            ("rough", ROUGH_METAL),
        ];
        for (name, orm) in orms {
            let [o, r, m] = orm;
            assets.write(
                &format!("{name}.png"),
                REFERENCE.0,
                REFERENCE.1,
                [o, r, m, 255],
            );
        }
        let floor = assets.load("floor.png");
        let wall = assets.load("wall.png");
        Self {
            assets,
            floor,
            wall,
        }
    }

    /// The floor, lying on the ground under the camera, of the ORM map `orm`.
    fn floor(&mut self, orm: &str) -> Sprite {
        let orm_map = self.assets.load(&format!("{orm}.png"));
        Sprite::new(self.floor, WorldPos::ZERO)
            .with_orientation(Orientation::Flat)
            .with_orm_map(orm_map)
    }

    /// The wall, standing on the ground at `WALL`.
    fn wall(&self) -> Sprite {
        Sprite::new(self.wall, WALL)
    }

    /// The wall, with an even depth map that adds `tiles` of depth to each of its pixels.
    fn wall_with_depth(&mut self, tiles: f32) -> Sprite {
        let name = format!("wall_depth_{tiles}.png");
        self.assets.write_even_depth_map(&name, 8, 8, tiles);
        let depth_map = self.assets.load_depth_map(&name);
        self.wall().with_depth_map(depth_map)
    }

    /// Draws `sprites`, through a camera at `camera`, into a target of `size` pixels.
    fn draw(
        &self,
        camera: WorldPos,
        size: (u32, u32),
        sprites: impl IntoIterator<Item = Sprite>,
    ) -> Pixels {
        let gpu = Gpu::shared();
        let mut frame = gpu.frame(config());
        let mut world = world(camera);
        for sprite in sprites {
            world.spawn(sprite);
        }
        gpu.draw(&mut frame, &mut world, &self.assets.assets, size)
            .exact()
    }
}

/// How much redder than green `pixel` is.
fn redness(pixel: [u8; 4]) -> i32 {
    i32::from(pixel[0]) - i32::from(pixel[1])
}

/// The colour the white floor of `orm` shows when it reflects only the default ambient light.
fn floor_lit_by_the_ambient_light(orm: [u8; 3]) -> [u8; 4] {
    let normal = decode(normal_map_texel(world_up(&config().projection)));
    super::tonemapped(lit(rgb(WHITE), normal, orm, &AmbientLight::default()))
}

#[test]
fn a_polished_floor_reflects_the_wall_standing_on_it() {
    let mut scene = Scene::new();
    let floor = scene.floor("polished");
    let pixels = scene.draw(WorldPos::ZERO, REFERENCE, [floor, scene.wall()]);
    let (x, y) = UNDER_THE_WALL;
    let reflected = pixels.at(x, y);
    assert!(redness(reflected) > 100, "{reflected:?}");
    // Beside the wall, the ray leaves the top of the screen without meeting anything.
    assert_close(
        pixels.at(8, y),
        floor_lit_by_the_ambient_light(POLISHED_METAL),
        "beside the wall",
    );
}

#[test]
fn a_rough_floor_reflects_the_ambient_light_alone() {
    let mut scene = Scene::new();
    let floor = scene.floor("rough");
    let pixels = scene.draw(WorldPos::ZERO, REFERENCE, [floor, scene.wall()]);
    let (x, y) = UNDER_THE_WALL;
    assert_close(
        pixels.at(x, y),
        floor_lit_by_the_ambient_light(ROUGH_METAL),
        "under the wall",
    );
}

#[test]
fn a_polished_floor_with_nothing_to_reflect_reflects_the_ambient_light() {
    let mut scene = Scene::new();
    let floor = scene.floor("polished");
    let pixels = scene.draw(WorldPos::ZERO, REFERENCE, [floor]);
    let expected = floor_lit_by_the_ambient_light(POLISHED_METAL);
    for y in (0..REFERENCE.1).step_by(3) {
        for x in (0..REFERENCE.0).step_by(5) {
            assert_close(pixels.at(x, y), expected, &format!("({x}, {y})"));
        }
    }
}

#[test]
fn frames_without_an_orm_map_draw_no_reflection() {
    let gpu = Gpu::shared();
    let mut scene = Scene::new();
    let mut pass = gpu.sprite_pass(config());
    let mut unmapped = world(WorldPos::ZERO);
    unmapped.spawn(scene.wall());
    gpu.prepare(&mut pass, &mut unmapped, &scene.assets.assets, REFERENCE);
    // The lit image is not even created.
    assert_eq!(pass.reflections().levels(), 0);
    assert!(pass.reflections().lit_image().is_none());

    let mut mapped = world(WorldPos::ZERO);
    mapped.spawn(scene.wall());
    mapped.spawn(scene.floor("polished"));
    gpu.prepare(&mut pass, &mut mapped, &scene.assets.assets, REFERENCE);
    assert!(pass.reflections().levels() > 1);
    assert!(pass.reflections().lit_image().is_some());

    gpu.prepare(&mut pass, &mut unmapped, &scene.assets.assets, REFERENCE);
    assert!(pass.reflections().lit_image().is_none());
}

#[test]
fn roughness_blurs_the_reflection() {
    let mut scene = Scene::new();
    let polished = scene.floor("polished");
    let satin = scene.floor("satin");
    let sharp = scene.draw(WorldPos::ZERO, REFERENCE, [polished, scene.wall()]);
    let blurred = scene.draw(WorldPos::ZERO, REFERENCE, [satin, scene.wall()]);
    // Just inside the left side of the reflection, the blur mixes the wall with the floor beside
    // it: the reflection is still there, but less red.
    let (sharp, blurred) = (sharp.at(29, 14), blurred.at(29, 14));
    assert!(redness(blurred) > 20, "{blurred:?}");
    assert!(
        redness(blurred) < redness(sharp) - 20,
        "{sharp:?} {blurred:?}"
    );
}

#[test]
fn the_reflection_fades_out_towards_the_edge_of_the_screen() {
    let mut scene = Scene::new();
    // Four times the reference resolution, so that the fade spans a dozen pixels. The camera
    // moves the wall up by one pixel at a time, until its foot reaches the top of the screen;
    // the pixel of the floor that follows it, under its foot, reflects its foot.
    let scale = 4;
    let size = (REFERENCE.0 * scale, REFERENCE.1 * scale);
    let (x, y) = UNDER_THE_WALL;
    let foot = 8 * scale;
    let mut reddest = Vec::new();
    for k in 0..foot {
        #[expect(clippy::cast_precision_loss, reason = "a few dozen pixels")]
        let step = k as f32 / foot as f32;
        let camera = WorldPos::new(step, step, 0.0);
        let floor = scene.floor("polished");
        let pixels = scene.draw(camera, size, [floor, scene.wall()]);
        reddest.push(redness(pixels.at(x * scale, y * scale - 1 - k)));
    }
    let full = reddest[0];
    assert!(full > 100, "{reddest:?}");
    // It fades out without a visible edge: never brighter as the wall rises, never by more than
    // a fifth of the full reflection from one pixel to the next, through values in between, to
    // nothing.
    for pair in reddest.windows(2) {
        assert!(pair[1] <= pair[0] + 2, "{reddest:?}");
        assert!(pair[0] - pair[1] < full / 5, "{reddest:?}");
    }
    let between = reddest
        .iter()
        .filter(|&&red| red > full / 4 && red < full * 3 / 4);
    assert!(between.count() >= 3, "{reddest:?}");
    assert!(reddest[reddest.len() - 1] < full / 10, "{reddest:?}");
}

#[test]
fn the_rays_meet_the_depths_of_the_depth_maps() {
    let mut scene = Scene::new();
    let (x, y) = UNDER_THE_WALL;
    let floor = scene.floor("polished");
    let flat = scene.wall_with_depth(0.0);
    let even = scene.draw(WorldPos::ZERO, REFERENCE, [floor, flat]);
    assert!(redness(even.at(x, y)) > 100, "{:?}", even.at(x, y));
    // Pushed a tile back, the wall is further than the ray goes before it leaves the top of the
    // screen: the floor reflects the ambient light alone.
    let back = scene.wall_with_depth(-1.0);
    let pushed = scene.draw(WorldPos::ZERO, REFERENCE, [floor, back]);
    assert_close(
        pushed.at(x, y),
        floor_lit_by_the_ambient_light(POLISHED_METAL),
        "under the wall pushed back",
    );
}

#[test]
fn a_surface_does_not_reflect_the_back_of_another() {
    let mut scene = Scene::new();
    // An upright plate of polished metal, without a depth map, whose normal map turns it to the
    // right: its pixels reflect to the right and back, along its own plane, whose depths they go
    // behind at once. What they meet there faces away from them: they reflect the ambient light.
    let normal = Vec3::new(0.8, 0.0, 0.6);
    let texel = normal_map_texel(normal);
    // Gold, which a reflection of itself would tint further than the ambient light.
    let gold = [255, 200, 80, 255];
    scene.assets.write("plate.png", 16, 8, gold);
    scene.assets.write("plate_normal.png", 16, 8, texel);
    let [o, r, m] = POLISHED_METAL;
    scene.assets.write("plate_orm.png", 16, 8, [o, r, m, 255]);
    let plate = Sprite::new(scene.assets.load("plate.png"), WorldPos::ZERO)
        .with_normal_map(scene.assets.load("plate_normal.png"))
        .with_orm_map(scene.assets.load("plate_orm.png"));
    let pixels = scene.draw(WorldPos::ZERO, REFERENCE, [plate]);
    let expected = super::tonemapped(lit(
        rgb(gold),
        decode(texel),
        POLISHED_METAL,
        &AmbientLight::default(),
    ));
    for x in 25..39 {
        assert_close(pixels.at(x, 16), expected, &format!("({x}, 16)"));
    }
}
