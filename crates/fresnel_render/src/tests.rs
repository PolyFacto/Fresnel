//! Tests that draw into a target and read its pixels back, on the software adapter of the
//! system: WARP on Windows, lavapipe on Linux.

use fresnel_assets::{Handle, Image};
use fresnel_ecs::World;
use fresnel_math::{IsoProjection, Vec2, WorldPos};

use crate::test_support::{Gpu, TestAssets};
use crate::{Camera, Placement, RenderConfig, Sprite};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const BACKGROUND: [u8; 4] = [0, 0, 0, 255];
const HALF_RED: [u8; 4] = [255, 0, 0, 128];
const HALF_BLUE: [u8; 4] = [0, 0, 255, 128];
/// A channel of an opaque colour half covered by another one is brighter than this, the blending
/// being linear and the target sRGB.
const MIXED: u8 = 150;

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
    let gpu = Gpu::shared();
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
    let gpu = Gpu::shared();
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
    let gpu = Gpu::shared();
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

/// Two world positions that project to the same screen position, (0, 8), the target pixel
/// (32, 24): `BEHIND`, and `IN_FRONT`, one tile closer to the camera.
const BEHIND: WorldPos = WorldPos::new(1.0, 1.0, 0.0);
const IN_FRONT: WorldPos = WorldPos::new(2.0, 2.0, 1.0);

/// Draws a world holding a sprite of `behind` at `BEHIND` and a sprite of `in_front` at
/// `IN_FRONT`, once with each order of the entities, and returns the pixel they share each time.
fn draw_both_orders(
    gpu: &Gpu,
    pass: &mut crate::pass::SpritePass,
    assets: &TestAssets,
    behind: Handle<Image>,
    in_front: Handle<Image>,
) -> [[u8; 4]; 2] {
    draw_both_orders_at(
        gpu,
        pass,
        assets,
        Sprite::new(behind, BEHIND),
        Sprite::new(in_front, IN_FRONT),
    )
}

/// Draws a world holding the sprites `first` and `second`, once with each order of the entities,
/// and returns the pixel (32, 24) each time.
fn draw_both_orders_at(
    gpu: &Gpu,
    pass: &mut crate::pass::SpritePass,
    assets: &TestAssets,
    first: Sprite,
    second: Sprite,
) -> [[u8; 4]; 2] {
    [[first, second], [second, first]].map(|sprites| {
        let mut world = world(WorldPos::ZERO);
        for sprite in sprites {
            world.spawn(sprite);
        }
        gpu.draw(pass, &mut world, &assets.assets, REFERENCE)
            .at(32, 24)
    })
}

#[test]
fn sprite_in_front_hides_the_one_behind_whatever_the_drawing_order() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write("blue.png", 4, 4, BLUE);
    let red = assets.load("red.png");
    let blue = assets.load("blue.png");
    let mut pass = gpu.sprite_pass(config());

    // Each order of the entities, and each order of the images, which the opaque pass draws in.
    assert_eq!(
        draw_both_orders(gpu, &mut pass, &assets, red, blue),
        [BLUE; 2]
    );
    assert_eq!(
        draw_both_orders(gpu, &mut pass, &assets, blue, red),
        [RED; 2]
    );
}

#[test]
fn semi_transparent_pixels_are_blended_over_the_opaque_ones_behind() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write("glass.png", 4, 4, HALF_BLUE);
    let red = assets.load("red.png");
    let glass = assets.load("glass.png");
    let mut pass = gpu.sprite_pass(config());

    for [red, _, blue, alpha] in draw_both_orders(gpu, &mut pass, &assets, red, glass) {
        assert!(red > MIXED && blue > MIXED, "red and blue are mixed");
        assert_eq!(alpha, u8::MAX);
    }
}

#[test]
fn opaque_pixels_hide_the_semi_transparent_ones_behind() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("glass.png", 4, 4, HALF_BLUE);
    assets.write("red.png", 4, 4, RED);
    let glass = assets.load("glass.png");
    let red = assets.load("red.png");
    let mut pass = gpu.sprite_pass(config());

    assert_eq!(
        draw_both_orders(gpu, &mut pass, &assets, glass, red),
        [RED; 2]
    );
}

#[test]
fn semi_transparent_sprites_are_blended_back_to_front() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red_glass.png", 4, 4, HALF_RED);
    assets.write("blue_glass.png", 4, 4, HALF_BLUE);
    let red = assets.load("red_glass.png");
    let blue = assets.load("blue_glass.png");
    let mut pass = gpu.sprite_pass(config());

    // The sprite drawn last, in front, covers half of the one behind it.
    for [r, _, b, _] in draw_both_orders(gpu, &mut pass, &assets, red, blue) {
        assert!(b > r, "blue is in front");
    }
    for [r, _, b, _] in draw_both_orders(gpu, &mut pass, &assets, blue, red) {
        assert!(r > b, "red is in front");
    }
}

#[test]
fn sprites_of_equal_depth_keep_one_order_in_both_passes() {
    let gpu = Gpu::shared();

    // The image loaded last is in front: the opaque one hides all of the semi-transparent one.
    let mut assets = TestAssets::new();
    assets.write("glass.png", 4, 4, HALF_BLUE);
    assets.write("red.png", 4, 4, RED);
    let glass = assets.load("glass.png");
    let red = assets.load("red.png");
    let mut pass = gpu.sprite_pass(config());
    assert_eq!(
        draw_both_orders_at(
            gpu,
            &mut pass,
            &assets,
            Sprite::new(glass, BEHIND),
            Sprite::new(red, BEHIND)
        ),
        [RED; 2]
    );

    // The semi-transparent one, loaded last, is blended over the opaque one.
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write("glass.png", 4, 4, HALF_BLUE);
    let red = assets.load("red.png");
    let glass = assets.load("glass.png");
    let mut pass = gpu.sprite_pass(config());
    for [red, _, blue, alpha] in draw_both_orders_at(
        gpu,
        &mut pass,
        &assets,
        Sprite::new(glass, BEHIND),
        Sprite::new(red, BEHIND),
    ) {
        assert!(red > MIXED && blue > MIXED, "red and blue are mixed");
        assert_eq!(alpha, u8::MAX);
    }
}

#[test]
fn sprites_are_filtered() {
    let gpu = Gpu::shared();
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
    let gpu = Gpu::shared();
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
    let gpu = Gpu::shared();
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
