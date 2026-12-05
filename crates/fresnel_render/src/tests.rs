//! Tests that draw into a target and read its pixels back, on the software adapter of the
//! system: WARP on Windows, lavapipe on Linux.

use fresnel_ecs::World;
use fresnel_math::{IsoProjection, Vec2, WorldPos};

use crate::test_support::{Gpu, TestAssets};
use crate::{Camera, Placement, RenderConfig, Sprite};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const BACKGROUND: [u8; 4] = [0, 0, 0, 255];

/// A small reference resolution, so that the targets stay small.
const REFERENCE: (u32, u32) = (64, 32);

/// Tiles of 16×8 pixels: `+x` moves a position by (8, 4) pixels, `+y` by (-8, 4), `+z` by
/// (0, -8).
fn config() -> RenderConfig {
    RenderConfig {
        reference_size: REFERENCE,
        ..RenderConfig::new(IsoProjection::new(Vec2::new(16.0, 8.0), 8.0))
    }
}

/// A world with a camera at `camera`.
fn world(camera: WorldPos) -> World {
    let mut world = World::new();
    world.spawn(Camera::new(camera));
    world
}

#[test]
fn sprite_is_drawn_at_its_position_through_the_camera() {
    let gpu = Gpu::new();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    let red = assets.load("red.png");
    let mut pass = gpu.sprite_pass(config());

    // The camera is at the centre of the target, (32, 16), and so is the centre of the sprite.
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(
        pixels.row(14, 29..35),
        [BACKGROUND, RED, RED, RED, RED, BACKGROUND]
    );
    assert_eq!(pixels.at(30, 13), BACKGROUND);
    assert_eq!(pixels.at(33, 17), RED);
    assert_eq!(pixels.at(33, 18), BACKGROUND);

    // Moving the camera by one tile along `x` moves the sprite by (-8, -4) pixels.
    let mut world = self::world(WorldPos::new(1.0, 0.0, 0.0));
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(
        pixels.row(10, 21..27),
        [BACKGROUND, RED, RED, RED, RED, BACKGROUND]
    );
    assert_eq!(pixels.at(22, 9), BACKGROUND);
}

#[test]
fn grid_sprite_is_drawn_at_the_centre_of_its_tile() {
    let gpu = Gpu::new();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    let red = assets.load("red.png");
    let mut pass = gpu.sprite_pass(config());

    // The centre of the tile (1, 0, 0) is (1.5, 0.5, 0), which projects to (8, 8).
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, Placement::grid(1, 0, 0)));
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(
        pixels.row(22, 37..43),
        [BACKGROUND, RED, RED, RED, RED, BACKGROUND]
    );
    assert_eq!(pixels.at(38, 21), BACKGROUND);
    assert_eq!(pixels.at(41, 25), RED);
}

#[test]
fn larger_screen_scales_the_view_and_shows_more_of_the_world() {
    let gpu = Gpu::new();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    let red = assets.load("red.png");
    let mut pass = gpu.sprite_pass(config());

    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    // Projects to (0, 20): below the 32 pixels high reference resolution, centred on the camera.
    world.spawn(Sprite::new(red, WorldPos::new(2.5, 2.5, 0.0)));

    // The reference resolution fits twice in the width: each reference pixel covers 2×2
    // pixels, and the height shows 48 reference pixels instead of 32.
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, (128, 96));
    assert_eq!(pixels.row(44, 59..69), {
        let mut row = vec![RED; 10];
        row[0] = BACKGROUND;
        row[9] = BACKGROUND;
        row
    });
    assert_eq!(pixels.at(60, 43), BACKGROUND);
    assert_eq!(pixels.at(67, 51), RED);
    assert_eq!(pixels.at(67, 52), BACKGROUND);
    assert_eq!(pixels.at(64, 88), RED);

    // At the reference resolution, the second sprite is out of the screen.
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 31), BACKGROUND);
}

#[test]
fn sprite_in_front_is_drawn_last_whatever_the_order_of_the_entities() {
    let gpu = Gpu::new();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write("blue.png", 4, 4, BLUE);
    let red = assets.load("red.png");
    let blue = assets.load("blue.png");
    let mut pass = gpu.sprite_pass(config());

    // Both project to (0, 8); the second one is one tile closer to the camera.
    let back = WorldPos::new(1.0, 1.0, 0.0);
    let front = WorldPos::new(2.0, 2.0, 1.0);
    for (first, second) in [((red, back), (blue, front)), ((blue, front), (red, back))] {
        let mut world = world(WorldPos::ZERO);
        world.spawn(Sprite::new(first.0, first.1));
        world.spawn(Sprite::new(second.0, second.1));
        let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
        assert_eq!(pixels.at(32, 24), BLUE);
    }
}

#[test]
fn sprites_are_filtered() {
    let gpu = Gpu::new();
    let mut assets = TestAssets::new();
    assets.write_pixels("red_blue.png", 2, 1, &[RED, BLUE].concat());
    let image = assets.load("red_blue.png");
    let mut pass = gpu.sprite_pass(config());

    // 16×8 pixels on the screen, from (24, 12).
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(image, WorldPos::ZERO).with_scale(8.0));
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(24, 16), RED);
    assert_eq!(pixels.at(39, 16), BLUE);
    let [red, _, blue, _] = pixels.at(31, 16);
    assert!(red > 0 && blue > 0, "the middle mixes red and blue");
}

#[test]
fn nothing_but_the_background_without_camera_or_loaded_image() {
    let gpu = Gpu::new();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    let red = assets.load("red.png");
    let missing = assets.assets.load("missing.png");
    let mut pass = gpu.sprite_pass(RenderConfig {
        clear_color: [10, 20, 30],
        ..config()
    });

    let mut world = World::new();
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), [10, 20, 30, 255]);

    let mut world = self::world(WorldPos::ZERO);
    world.spawn(Sprite::new(missing, WorldPos::ZERO));
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), [10, 20, 30, 255]);
}

#[test]
fn reloaded_image_is_drawn_in_its_new_version() {
    let gpu = Gpu::new();
    let mut assets = TestAssets::new();
    assets.write("sprite.png", 4, 4, RED);
    let image = assets.load("sprite.png");
    let mut pass = gpu.sprite_pass(config());
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(image, WorldPos::ZERO));
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), RED);

    // Larger, to check that the new size is drawn too.
    assets.write("sprite.png", 6, 6, BLUE);
    assets.wait_reload();
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.row(13, 28..36), {
        let mut row = vec![BLUE; 8];
        row[0] = BACKGROUND;
        row[7] = BACKGROUND;
        row
    });
}
