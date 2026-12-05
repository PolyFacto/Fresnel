//! Tests that draw into a target and read its pixels back, on the software adapter of the
//! system: WARP on Windows, lavapipe on Linux.

use fresnel_assets::{Handle, Image};
use fresnel_ecs::World;
use fresnel_math::{IsoProjection, Vec2, WorldPos};
use fresnel_spatial::{Position, SpatialIndex};

use crate::test_support::{Gpu, TestAssets, index_positions};
use crate::{Camera, Line, Orientation, Placement, Region, RenderConfig, Sprite};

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

/// The anchor of a character: its feet, at the bottom centre of its image.
const FEET: Vec2 = Vec2::new(0.5, 1.0);

/// Draws a red character of 4×8 pixels standing at `character`, and a blue flat floor of 16×8
/// pixels at `floor`, once with each order of the entities, and returns the pixels of the
/// column 32, from row `rows.start` included to `rows.end` excluded, each time.
fn draw_character_and_floor(
    character: WorldPos,
    floor: WorldPos,
    rows: std::ops::Range<u32>,
) -> [Vec<[u8; 4]>; 2] {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 8, RED);
    assets.write("floor.png", 16, 8, BLUE);
    let red = assets.load("red.png");
    let floor_image = assets.load("floor.png");
    let mut pass = gpu.sprite_pass(config());
    let character = Sprite::new(red, character).with_anchor(FEET);
    let floor = Sprite::new(floor_image, floor).with_orientation(Orientation::Flat);
    [[character, floor], [floor, character]].map(|sprites| {
        let mut world = world(WorldPos::ZERO);
        for sprite in sprites {
            world.spawn(sprite);
        }
        let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
        rows.clone().map(|y| pixels.at(32, y)).collect()
    })
}

#[test]
fn floor_closer_than_the_feet_does_not_hide_the_character() {
    // The character projects to (0, 0.5): the top left corner of its image, at the target pixel
    // (30, 8.5), is rounded down to the row 9, and its anchor is the bottom edge of the row 16.
    // The centre of the floor, closer to the camera than the feet, projects to (0, 2.5): its
    // image covers the rows 15 to 22, from above the feet to below them.
    let character = WorldPos::new(0.0625, 0.0625, 0.0);
    let floor = WorldPos::new(0.3125, 0.3125, 0.0);
    let mut column = vec![RED; 8];
    column.extend([BLUE; 6]);
    for drawn in draw_character_and_floor(character, floor, 9..23) {
        assert_eq!(drawn, column);
    }
}

#[test]
fn raised_floor_in_front_hides_the_character() {
    // The character stands at the origin: its image covers the rows 8 to 15. A flat floor one
    // unit higher and one tile closer, at (1, 1, 1), covers the rows 12 to 19.
    let character = WorldPos::ZERO;
    let floor = WorldPos::new(1.0, 1.0, 1.0);
    let mut column = vec![RED; 4];
    column.extend([BLUE; 8]);
    for drawn in draw_character_and_floor(character, floor, 8..20) {
        assert_eq!(drawn, column);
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

/// Writes a sprite sheet of two frames of 4×4 pixels side by side, red on the left and blue on
/// the right, and loads it.
fn red_blue_sheet(assets: &mut TestAssets) -> Handle<Image> {
    let row = [[RED; 4], [BLUE; 4]].concat();
    assets.write_pixels("sheet.png", 8, 4, &row.repeat(4).concat());
    assets.load("sheet.png")
}

#[test]
fn region_draws_its_part_of_the_image() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    let sheet = red_blue_sheet(&mut assets);
    let mut pass = gpu.sprite_pass(config());

    // Each frame is drawn as a 4×4 sprite, centred on the camera, as a whole 4×4 image is.
    for (x, color) in [(0, RED), (4, BLUE)] {
        let mut world = world(WorldPos::ZERO);
        world.spawn(Sprite::new(sheet, WorldPos::ZERO).with_region(Region::new(x, 0, 4, 4)));
        let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
        assert_eq!(
            pixels.row(14, 29..35),
            [BACKGROUND, color, color, color, color, BACKGROUND]
        );
        assert_eq!(pixels.at(30, 13), BACKGROUND);
        assert_eq!(pixels.at(33, 17), color);
        assert_eq!(pixels.at(33, 18), BACKGROUND);
    }
}

#[test]
fn neighbouring_frames_do_not_bleed_into_a_region() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    let sheet = red_blue_sheet(&mut assets);
    let mut pass = gpu.sprite_pass(config());

    // A screen 1.5 times the reference resolution, and a scale that is not a whole number: the
    // filtering mixes the texels of each frame with their neighbours.
    let target = (96, 48);
    for (x, color, other) in [(0, RED, BLUE), (4, BLUE, RED)] {
        let mut world = world(WorldPos::ZERO);
        world.spawn(
            Sprite::new(sheet, WorldPos::ZERO)
                .with_region(Region::new(x, 0, 4, 4))
                .with_scale(2.5),
        );
        let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, target);
        let mut drawn = 0;
        for y in 0..target.1 {
            for pixel in pixels.row(y, 0..target.0) {
                assert!(
                    pixel == color || pixel == BACKGROUND,
                    "{pixel:?} mixes the frame of {other:?} into the one of {color:?}"
                );
                drawn += usize::from(pixel == color);
            }
        }
        // 10×10 reference pixels, 15×15 pixels of the target.
        assert_eq!(drawn, 15 * 15);
    }
}

#[test]
fn region_out_of_the_image_is_not_drawn() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    let sheet = red_blue_sheet(&mut assets);
    let mut pass = gpu.sprite_pass(config());

    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(sheet, WorldPos::ZERO).with_region(Region::new(6, 0, 4, 4)));
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), BACKGROUND);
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

#[test]
fn with_a_spatial_index_only_the_sprites_of_its_entities_are_drawn() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write("blue.png", 4, 4, BLUE);
    let red = assets.load("red.png");
    let blue = assets.load("blue.png");
    let mut pass = gpu.sprite_pass(config());

    // The red sprite has a position, at the centre of the target; the blue one has none, and
    // would be drawn around the pixel (40, 20).
    let mut world = world(WorldPos::ZERO);
    world.spawn((
        Position::new(WorldPos::ZERO),
        Sprite::new(red, WorldPos::ZERO),
    ));
    world.spawn(Sprite::new(blue, WorldPos::new(1.0, 0.0, 0.0)));
    index_positions(&mut world);
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), RED);
    assert_eq!(pixels.at(40, 20), BACKGROUND);

    // Without an index, every sprite is looked at.
    world.remove_resource::<SpatialIndex>();
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), RED);
    assert_eq!(pixels.at(40, 20), BLUE);
}

#[test]
fn tall_sprite_whose_position_is_below_the_screen_is_drawn() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("wall.png", 4, 80, RED);
    let wall = assets.load("wall.png");

    // The feet of the wall project to (0, 48), 32 pixels below the target, and its top to
    // (0, -32), above it: it covers the whole height of the column 32.
    let position = WorldPos::new(6.0, 6.0, 0.0);
    let mut world = world(WorldPos::ZERO);
    world.spawn((
        Position::new(position),
        Sprite::new(wall, position).with_anchor(Vec2::new(0.5, 1.0)),
    ));
    index_positions(&mut world);
    let mut pass = gpu.sprite_pass(config());
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    for y in [0, 16, 31] {
        assert_eq!(pixels.at(32, y), RED, "row {y}");
    }

    // A reach shorter than the wall leaves its position out of the area the index is asked for.
    let mut pass = gpu.sprite_pass(RenderConfig {
        sprite_reach: 4.0,
        ..config()
    });
    let pixels = gpu.draw(&mut pass, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), BACKGROUND);
}

/// The `i`-th point of the R2 sequence, spread evenly over the square of `side` tiles centred on
/// the origin: points that cover the square without a generator of random numbers.
fn spread(i: u16, side: f32) -> Vec2 {
    const R2: Vec2 = Vec2::new(0.754_877_7, 0.569_840_3);
    let fraction = (R2 * f32::from(i)).fract();
    (fraction - 0.5) * side
}

#[test]
fn the_index_keeps_the_sprites_a_scan_of_every_sprite_keeps() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("small.png", 4, 4, RED);
    assets.write("tall.png", 6, 30, BLUE);
    assets.write("wide.png", 20, 4, HALF_RED);
    let images = [
        assets.load("small.png"),
        assets.load("tall.png"),
        assets.load("wide.png"),
    ];
    let anchors = [Vec2::splat(0.5), Vec2::new(0.5, 1.0), Vec2::ZERO, Vec2::ONE];
    // The tall image, 3 units high, reaches 30 + 3 × 8 pixels from the ground under it.
    let mut pass = gpu.sprite_pass(RenderConfig {
        sprite_reach: 60.0,
        ..config()
    });

    let mut world = World::new();
    let camera = world.spawn(Camera::new(WorldPos::ZERO));
    let count: u16 = 3_000;
    for i in 0..count {
        let ground = spread(i, 80.0);
        let height = f32::from(i % 4);
        let position = WorldPos::new(ground.x, ground.y, height);
        let sprite = Sprite::new(images[usize::from(i) % images.len()], position)
            .with_anchor(anchors[usize::from(i / 3) % anchors.len()]);
        world.spawn((Position::new(position), sprite));
    }

    let targets = [REFERENCE, (128, 96), (64, 64)];
    for (view, centre) in [
        WorldPos::ZERO,
        WorldPos::new(10.0, -5.0, 0.0),
        WorldPos::new(-30.0, 25.0, 2.0),
        WorldPos::new(38.0, 38.0, 0.0),
        WorldPos::new(-45.0, 0.0, 1.0),
    ]
    .into_iter()
    .enumerate()
    {
        world.get_mut::<Camera>(camera).unwrap().position = centre;
        let target = targets[view % targets.len()];
        index_positions(&mut world);
        gpu.prepare(&mut pass, &mut world, &assets.assets, target);
        let found = pass.instances().to_vec();
        world.remove_resource::<SpatialIndex>();
        gpu.prepare(&mut pass, &mut world, &assets.assets, target);
        let scanned = pass.instances();
        assert_eq!(found, scanned, "camera at {centre:?}");
        assert!(scanned.len() < usize::from(count), "camera at {centre:?}");
        if view < 3 {
            assert!(!scanned.is_empty(), "camera at {centre:?}");
        }
    }
}

/// A line from the camera at the origin to the right on the screen, 16 reference pixels long: one
/// tile along `x`, one back along `y`.
fn line_to_the_right(color: [u8; 4]) -> Line {
    Line::new(WorldPos::ZERO, WorldPos::new(1.0, -1.0, 0.0), color)
}

#[test]
fn line_is_drawn_over_the_sprites() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    let red = assets.load("red.png");
    let mut pass = gpu.sprite_pass(config());
    let mut lines = gpu.line_pass(&pass, &config());

    // The sprite covers the pixels (30, 14) to (33, 17). The line goes from (32, 16) to (48, 16),
    // 2 pixels wide, and 1 pixel further at each end: the pixels (31, 15) to (48, 16).
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    let line = [line_to_the_right(BLUE)];
    let pixels = gpu.draw_with_lines(
        &mut pass,
        Some((&mut lines, &line)),
        &mut world,
        &assets.assets,
        REFERENCE,
    );
    assert_eq!(pixels.row(15, 29..34), [BACKGROUND, RED, BLUE, BLUE, BLUE]);
    assert_eq!(pixels.row(16, 47..50), [BLUE, BLUE, BACKGROUND]);
    assert_eq!(pixels.at(40, 14), BACKGROUND);
    assert_eq!(pixels.at(40, 17), BACKGROUND);
    assert_eq!(pixels.at(33, 14), RED);
    assert_eq!(pixels.at(33, 17), RED);
}

#[test]
fn semi_transparent_line_is_blended_over_the_sprites() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    let red = assets.load("red.png");
    let mut pass = gpu.sprite_pass(config());
    let mut lines = gpu.line_pass(&pass, &config());

    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    let line = [line_to_the_right(HALF_BLUE)];
    let pixels = gpu.draw_with_lines(
        &mut pass,
        Some((&mut lines, &line)),
        &mut world,
        &assets.assets,
        REFERENCE,
    );
    let [r, g, b, _] = pixels.at(33, 15);
    assert!(r > MIXED && b > MIXED && g == 0, "{:?}", pixels.at(33, 15));
}

#[test]
fn line_width_follows_the_scale_of_the_screen() {
    let gpu = Gpu::shared();
    let assets = TestAssets::new();
    let mut pass = gpu.sprite_pass(config());
    let mut lines = gpu.line_pass(&pass, &config());

    // Twice the reference resolution: the line goes from (64, 32) to (96, 32), 4 pixels wide.
    let mut world = world(WorldPos::ZERO);
    let line = [line_to_the_right(BLUE)];
    let pixels = gpu.draw_with_lines(
        &mut pass,
        Some((&mut lines, &line)),
        &mut world,
        &assets.assets,
        (128, 64),
    );
    let column: Vec<_> = (29..35).map(|y| pixels.at(80, y)).collect();
    assert_eq!(column, [BACKGROUND, BLUE, BLUE, BLUE, BLUE, BACKGROUND]);
}

#[test]
fn without_a_camera_no_line_is_drawn() {
    let gpu = Gpu::shared();
    let assets = TestAssets::new();
    let mut pass = gpu.sprite_pass(config());
    let mut lines = gpu.line_pass(&pass, &config());

    let mut world = World::new();
    let line = [line_to_the_right(BLUE)];
    let pixels = gpu.draw_with_lines(
        &mut pass,
        Some((&mut lines, &line)),
        &mut world,
        &assets.assets,
        REFERENCE,
    );
    assert_eq!(pixels.at(40, 15), BACKGROUND);
    assert_eq!(pixels.at(40, 16), BACKGROUND);
}
