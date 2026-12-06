//! Tests that draw into a target and read its pixels back, on the software adapter of the
//! system: WARP on Windows, lavapipe on Linux.

use fresnel_assets::{DepthMap, Handle, Image};
use fresnel_ecs::World;
use fresnel_math::{IsoProjection, Vec2, WorldPos};
use fresnel_spatial::{Position, SpatialIndex};

use crate::frame::FramePasses;
use crate::pass::srgb_to_linear;
use crate::test_support::{Gpu, TestAssets, index_positions};
use crate::{Camera, Line, Orientation, Placement, Region, RenderConfig, Sprite, depth_map_sample};

mod lighting;
mod lights;
mod particles;
mod post;
mod reflections;
mod shadows;

const RED: [u8; 4] = [220, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 220, 255];
/// The colours the default ambient light shows the pixels of `RED` and `BLUE` in: they reflect a
/// little of the white light, which the toe of the tonemapping removes again
/// (`lighting::the_default_light_shows_the_images_almost_as_they_are` checks them).
const LIT_RED: [u8; 4] = [219, 5, 5, 255];
const LIT_BLUE: [u8; 4] = [5, 5, 219, 255];

/// `pixel`, or `LIT_RED` or `LIT_BLUE` if it is one away from it at most in each channel: the
/// software adapters light the pixels at different precisions, and round the lit colours
/// differently. The red, 218.67, is shown at 219 by WARP and at 218 by lavapipe.
pub(crate) fn as_lit(pixel: [u8; 4]) -> [u8; 4] {
    [LIT_RED, LIT_BLUE]
        .into_iter()
        .find(|lit| {
            lit.iter()
                .zip(pixel)
                .all(|(&lit, channel)| lit.abs_diff(channel) <= 1)
        })
        .unwrap_or(pixel)
}
const BACKGROUND: [u8; 4] = [0, 0, 0, 255];
const HALF_RED: [u8; 4] = [220, 0, 0, 128];
const HALF_BLUE: [u8; 4] = [0, 0, 220, 128];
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
    let mut frame = gpu.frame(config());

    // The camera is at the centre of the target, (32, 16), and so is the centre of the sprite.
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(
        pixels.row(14, 29..35),
        [BACKGROUND, LIT_RED, LIT_RED, LIT_RED, LIT_RED, BACKGROUND]
    );
    assert_eq!(pixels.at(30, 13), BACKGROUND);
    assert_eq!(pixels.at(33, 17), LIT_RED);
    assert_eq!(pixels.at(33, 18), BACKGROUND);

    // Moving the camera by one tile along `x` moves the sprite by (-8, -4) pixels.
    let mut world = self::world(WorldPos::new(1.0, 0.0, 0.0));
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(
        pixels.row(10, 21..27),
        [BACKGROUND, LIT_RED, LIT_RED, LIT_RED, LIT_RED, BACKGROUND]
    );
    assert_eq!(pixels.at(22, 9), BACKGROUND);
}

#[test]
fn grid_sprite_is_drawn_at_the_centre_of_its_tile() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    let red = assets.load("red.png");
    let mut frame = gpu.frame(config());

    // The centre of the tile (1, 0, 0) is (1.5, 0.5, 0), which projects to (8, 8).
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, Placement::grid(1, 0, 0)));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(
        pixels.row(22, 37..43),
        [BACKGROUND, LIT_RED, LIT_RED, LIT_RED, LIT_RED, BACKGROUND]
    );
    assert_eq!(pixels.at(38, 21), BACKGROUND);
    assert_eq!(pixels.at(41, 25), LIT_RED);
}

#[test]
fn larger_screen_scales_the_view_and_shows_more_of_the_world() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    let red = assets.load("red.png");
    let mut frame = gpu.frame(config());

    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    // Projects to (0, 20): below the 32 pixels high reference resolution, centred on the camera.
    world.spawn(Sprite::new(red, WorldPos::new(2.5, 2.5, 0.0)));

    // The reference resolution fits twice in the width: each reference pixel covers 2×2
    // pixels, and the height shows 48 reference pixels instead of 32.
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, (128, 96));
    assert_eq!(pixels.row(44, 59..69), {
        let mut row = vec![LIT_RED; 10];
        row[0] = BACKGROUND;
        row[9] = BACKGROUND;
        row
    });
    assert_eq!(pixels.at(60, 43), BACKGROUND);
    assert_eq!(pixels.at(67, 51), LIT_RED);
    assert_eq!(pixels.at(67, 52), BACKGROUND);
    assert_eq!(pixels.at(64, 88), LIT_RED);

    // At the reference resolution, the second sprite is out of the screen.
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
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
    frame: &mut FramePasses,
    assets: &TestAssets,
    behind: Handle<Image>,
    in_front: Handle<Image>,
) -> [[u8; 4]; 2] {
    draw_both_orders_at(
        gpu,
        frame,
        assets,
        Sprite::new(behind, BEHIND),
        Sprite::new(in_front, IN_FRONT),
    )
}

/// Draws a world holding the sprites `first` and `second`, once with each order of the entities,
/// and returns the pixel (32, 24) each time.
fn draw_both_orders_at(
    gpu: &Gpu,
    frame: &mut FramePasses,
    assets: &TestAssets,
    first: Sprite,
    second: Sprite,
) -> [[u8; 4]; 2] {
    draw_both_orders_at_pixel(gpu, frame, assets, [first, second], (32, 24))
}

/// Draws a world holding the sprites `first` and `second`, once with each order of the entities,
/// and returns the pixel `(x, y)` each time.
fn draw_both_orders_at_pixel(
    gpu: &Gpu,
    frame: &mut FramePasses,
    assets: &TestAssets,
    [first, second]: [Sprite; 2],
    (x, y): (u32, u32),
) -> [[u8; 4]; 2] {
    [[first, second], [second, first]].map(|sprites| {
        let mut world = world(WorldPos::ZERO);
        for sprite in sprites {
            world.spawn(sprite);
        }
        gpu.draw(frame, &mut world, &assets.assets, REFERENCE)
            .at(x, y)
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
    let mut frame = gpu.frame(config());

    // Each order of the entities, and each order of the images, which the opaque pass draws in.
    assert_eq!(
        draw_both_orders(gpu, &mut frame, &assets, red, blue),
        [LIT_BLUE; 2]
    );
    assert_eq!(
        draw_both_orders(gpu, &mut frame, &assets, blue, red),
        [LIT_RED; 2]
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
    let mut frame = gpu.frame(config());

    for [red, _, blue, alpha] in draw_both_orders(gpu, &mut frame, &assets, red, glass) {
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
    let mut frame = gpu.frame(config());

    assert_eq!(
        draw_both_orders(gpu, &mut frame, &assets, glass, red),
        [LIT_RED; 2]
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
    let mut frame = gpu.frame(config());

    // The sprite drawn last, in front, covers half of the one behind it.
    for [r, _, b, _] in draw_both_orders(gpu, &mut frame, &assets, red, blue) {
        assert!(b > r, "blue is in front");
    }
    for [r, _, b, _] in draw_both_orders(gpu, &mut frame, &assets, blue, red) {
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
    let mut frame = gpu.frame(config());
    assert_eq!(
        draw_both_orders_at(
            gpu,
            &mut frame,
            &assets,
            Sprite::new(glass, BEHIND),
            Sprite::new(red, BEHIND)
        ),
        [LIT_RED; 2]
    );

    // The semi-transparent one, loaded last, is blended over the opaque one.
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write("glass.png", 4, 4, HALF_BLUE);
    let red = assets.load("red.png");
    let glass = assets.load("glass.png");
    let mut frame = gpu.frame(config());
    for [red, _, blue, alpha] in draw_both_orders_at(
        gpu,
        &mut frame,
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
    let mut frame = gpu.frame(config());
    let character = Sprite::new(red, character).with_anchor(FEET);
    let floor = Sprite::new(floor_image, floor).with_orientation(Orientation::Flat);
    [[character, floor], [floor, character]].map(|sprites| {
        let mut world = world(WorldPos::ZERO);
        for sprite in sprites {
            world.spawn(sprite);
        }
        let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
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
    let mut column = vec![LIT_RED; 8];
    column.extend([LIT_BLUE; 6]);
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
    let mut column = vec![LIT_RED; 4];
    column.extend([LIT_BLUE; 8]);
    for drawn in draw_character_and_floor(character, floor, 8..20) {
        assert_eq!(drawn, column);
    }
}

/// How far the depth maps of the tests move a sprite, in tiles: far more than the ties between
/// sprites of equal depth, and less than the tile between `BEHIND` and `IN_FRONT`.
const MOVED_TILES: f32 = 0.5;

/// Writes red and blue images of 4×4 pixels, and a depth map of their size for each depth of
/// `tiles`, all into new assets; loads the images in the order `blue_first` says.
fn red_blue_and_depth_maps(
    blue_first: bool,
    blue: [u8; 4],
    tiles: &[f32],
) -> (
    TestAssets,
    Handle<Image>,
    Handle<Image>,
    Vec<Handle<DepthMap>>,
) {
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write("blue.png", 4, 4, blue);
    let (red, blue) = if blue_first {
        let blue = assets.load("blue.png");
        (assets.load("red.png"), blue)
    } else {
        let red = assets.load("red.png");
        (red, assets.load("blue.png"))
    };
    let maps = tiles
        .iter()
        .enumerate()
        .map(|(i, &tiles)| {
            let name = format!("depth_{i}.png");
            assets.write_even_depth_map(&name, 4, 4, tiles);
            assets.load_depth_map(&name)
        })
        .collect();
    (assets, red, blue, maps)
}

#[test]
fn depth_map_moves_the_opaque_pixels() {
    let gpu = Gpu::shared();
    // Of two sprites at the same position, the blue one is moved by its depth map, whichever
    // image the ties put in front.
    for blue_first in [false, true] {
        let (assets, red, blue, maps) =
            red_blue_and_depth_maps(blue_first, BLUE, &[MOVED_TILES, -MOVED_TILES]);
        let mut frame = gpu.frame(config());
        let red = Sprite::new(red, BEHIND);
        let closer = Sprite::new(blue, BEHIND).with_depth_map(maps[0]);
        let further = Sprite::new(blue, BEHIND).with_depth_map(maps[1]);
        assert_eq!(
            draw_both_orders_at(gpu, &mut frame, &assets, red, closer),
            [LIT_BLUE; 2]
        );
        assert_eq!(
            draw_both_orders_at(gpu, &mut frame, &assets, red, further),
            [LIT_RED; 2]
        );
    }
}

#[test]
fn depth_map_moves_the_semi_transparent_pixels() {
    let gpu = Gpu::shared();
    for blue_first in [false, true] {
        let (assets, red, glass, maps) =
            red_blue_and_depth_maps(blue_first, HALF_BLUE, &[MOVED_TILES, -MOVED_TILES]);
        let mut frame = gpu.frame(config());
        let red = Sprite::new(red, BEHIND);
        let closer = Sprite::new(glass, BEHIND).with_depth_map(maps[0]);
        let further = Sprite::new(glass, BEHIND).with_depth_map(maps[1]);
        for [red, _, blue, alpha] in draw_both_orders_at(gpu, &mut frame, &assets, red, closer) {
            assert!(red > MIXED && blue > MIXED, "red and blue are mixed");
            assert_eq!(alpha, u8::MAX);
        }
        assert_eq!(
            draw_both_orders_at(gpu, &mut frame, &assets, red, further),
            [LIT_RED; 2]
        );
    }
}

#[test]
fn depth_map_that_adds_nothing_draws_as_without_one() {
    let gpu = Gpu::shared();
    for blue_first in [false, true] {
        let (assets, red, blue, maps) = red_blue_and_depth_maps(blue_first, BLUE, &[0.0]);
        let mut frame = gpu.frame(config());
        let red = Sprite::new(red, BEHIND);
        let blue = Sprite::new(blue, BEHIND);
        assert_eq!(
            draw_both_orders_at(gpu, &mut frame, &assets, red, blue.with_depth_map(maps[0])),
            draw_both_orders_at(gpu, &mut frame, &assets, red, blue),
        );
    }
}

#[test]
fn region_takes_the_depths_of_its_own_frame() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write("sheet.png", 8, 4, BLUE);
    // The left frame is moved away from the camera, the right one towards it.
    let row = [
        [depth_map_sample(-MOVED_TILES); 4],
        [depth_map_sample(MOVED_TILES); 4],
    ]
    .concat();
    assets.write_depth_map("sheet_depth.png", 8, 4, &row.repeat(4));
    let red = assets.load("red.png");
    let sheet = assets.load("sheet.png");
    let depth = assets.load_depth_map("sheet_depth.png");
    let mut frame = gpu.frame(config());

    // A screen 1.5 times the reference resolution, and a scale that is not a whole number: the
    // depths of the frame next to a region never reach its edges.
    let target = (96, 48);
    for (x, color, other) in [(0, LIT_RED, LIT_BLUE), (4, LIT_BLUE, LIT_RED)] {
        let mut world = world(WorldPos::ZERO);
        world.spawn(Sprite::new(red, WorldPos::ZERO).with_scale(2.5));
        world.spawn(
            Sprite::new(sheet, WorldPos::ZERO)
                .with_depth_map(depth)
                .with_region(Region::new(x, 0, 4, 4))
                .with_scale(2.5),
        );
        let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, target);
        let mut drawn = 0;
        for y in 0..target.1 {
            for pixel in pixels.row(y, 0..target.0) {
                assert!(
                    pixel == color || pixel == BACKGROUND,
                    "{pixel:?}: the sprite of {other:?} shows in front of the one of {color:?}"
                );
                drawn += usize::from(pixel == color);
            }
        }
        assert_eq!(drawn, 15 * 15);
    }
}

/// The wall of the tests of the depth maps: upright, two tiles on each side of the origin along
/// `x`, at `y = 0`, and one unit high, so that its face covers the screen positions from
/// (-16, -16) to (16, 8). Returns its image and its depth map, of 32×24 pixels, the top left
/// corner of the image at (-16, -16), and the anchor of the image: the origin.
fn wall_image_and_depth_map() -> (Vec<u8>, Vec<u16>, Vec2) {
    const SIZE: (u32, u32) = (32, 24);
    let projection = config().projection;
    let mut pixels = Vec::new();
    let mut samples = Vec::new();
    for j in 0..SIZE.1 {
        for i in 0..SIZE.0 {
            // The screen position of the centre of the pixel, and the point of the face of the
            // wall there: tiles of 16×8 pixels and 8 pixels per unit of height.
            let x = f32::from(u16::try_from(i).unwrap()) - 16.0 + 0.5;
            let y = f32::from(u16::try_from(j).unwrap()) - 16.0 + 0.5;
            let face = WorldPos::new(x / 8.0, 0.0, (x / 2.0 - y) / 8.0);
            let on_face = (0.0..=1.0).contains(&face.0.z);
            pixels.extend(if on_face { BLUE } else { [0; 4] });
            // The depth the wall standing upright gives the row, at its height above the anchor.
            let plane = projection.depth(WorldPos::new(0.0, 0.0, -y / 8.0));
            let true_depth = projection.depth(face);
            samples.push(depth_map_sample(if on_face {
                true_depth - plane
            } else {
                0.0
            }));
        }
    }
    (pixels, samples, Vec2::new(0.5, 16.0 / 24.0))
}

#[test]
fn wall_with_its_depth_map_hides_what_is_behind_it_along_its_whole_length() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    let (pixels, samples, anchor) = wall_image_and_depth_map();
    assets.write_pixels("wall.png", 32, 24, &pixels);
    assets.write_depth_map("wall_depth.png", 32, 24, &samples);
    assets.write("hero.png", 4, 8, RED);
    let wall_image = assets.load("wall.png");
    let wall_depth = assets.load_depth_map("wall_depth.png");
    let hero = assets.load("hero.png");
    let mut frame = gpu.frame(config());
    let flat_wall = Sprite::new(wall_image, WorldPos::ZERO).with_anchor(anchor);
    let wall = flat_wall.with_depth_map(wall_depth);

    // A character half a tile behind the wall, at `x` along it, stands at the screen position
    // (8x + 4, 4x - 2): its image covers the columns 8x + 2 to 8x + 5, and the rows 4x - 10 to
    // 4x - 3. The wall covers the rows 4x - 6 to 4x + 1 of the column 8x + 4.
    for x in [-2_i8, -1, 0, 1] {
        let behind = Sprite::new(hero, WorldPos::new(f32::from(x), -0.5, 0.0)).with_anchor(FEET);
        let column = u32::try_from(32 + 8 * i32::from(x) + 4).unwrap();
        let row = |sy: i32| u32::try_from(16 + 4 * i32::from(x) + sy).unwrap();
        let hidden =
            draw_both_orders_at_pixel(gpu, &mut frame, &assets, [wall, behind], (column, row(-4)));
        assert_eq!(hidden, [LIT_BLUE; 2], "behind the wall at {x}");
        let above =
            draw_both_orders_at_pixel(gpu, &mut frame, &assets, [wall, behind], (column, row(-8)));
        assert_eq!(above, [LIT_RED; 2], "above the wall at {x}");
        // Without its depth map, the wall is a plane facing the camera: the characters behind its
        // right end are in front of it.
        let without = draw_both_orders_at_pixel(
            gpu,
            &mut frame,
            &assets,
            [flat_wall, behind],
            (column, row(-4)),
        );
        assert_eq!(
            without,
            [if x > 0 { LIT_RED } else { LIT_BLUE }; 2],
            "at {x}, without"
        );
    }

    // A character half a tile in front of the wall, at `x` along it, stands at the screen
    // position (8x - 4, 4x + 2): its image covers the rows 4x - 6 to 4x + 1, and the wall the
    // rows 4x - 10 to 4x - 3 of the column 8x - 4.
    for x in [-1_i8, 0, 1, 2] {
        let in_front = Sprite::new(hero, WorldPos::new(f32::from(x), 0.5, 0.0)).with_anchor(FEET);
        let pixel = (
            u32::try_from(32 + 8 * i32::from(x) - 4).unwrap(),
            u32::try_from(16 + 4 * i32::from(x) - 4).unwrap(),
        );
        let shown = draw_both_orders_at_pixel(gpu, &mut frame, &assets, [wall, in_front], pixel);
        assert_eq!(shown, [LIT_RED; 2], "in front of the wall at {x}");
        // Without its depth map, the left end of the wall hides the characters in front of it.
        let without =
            draw_both_orders_at_pixel(gpu, &mut frame, &assets, [flat_wall, in_front], pixel);
        assert_eq!(
            without,
            [if x < 0 { LIT_BLUE } else { LIT_RED }; 2],
            "at {x}, without"
        );
    }
}

#[test]
fn sprite_whose_depth_map_is_not_the_size_of_its_image_is_not_drawn() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    assets.write_even_depth_map("small.png", 4, 3, 0.0);
    let red = assets.load("red.png");
    let small = assets.load_depth_map("small.png");
    let missing = assets.assets.load::<DepthMap>("missing.png");
    let mut frame = gpu.frame(config());

    for depth_map in [small, missing] {
        let mut world = world(WorldPos::ZERO);
        world.spawn(Sprite::new(red, WorldPos::ZERO).with_depth_map(depth_map));
        let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
        assert_eq!(pixels.at(32, 16), BACKGROUND);
    }
}

#[test]
fn reloaded_depth_map_is_drawn_in_its_new_version() {
    let gpu = Gpu::shared();
    let (mut assets, red, blue, maps) = red_blue_and_depth_maps(false, BLUE, &[-MOVED_TILES]);
    let mut frame = gpu.frame(config());
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, BEHIND));
    world.spawn(Sprite::new(blue, BEHIND).with_depth_map(maps[0]));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 24), LIT_RED);

    assets.write_even_depth_map("depth_0.png", 4, 4, MOVED_TILES);
    // The watcher may first report the write of the first version, written just before it.
    let moved = depth_map_sample(MOVED_TILES);
    while assets.assets.get(maps[0]).unwrap().samples()[0] != moved {
        assets.wait_reload();
    }
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 24), LIT_BLUE);
}

#[test]
fn sprites_are_filtered() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write_pixels("red_blue.png", 2, 1, &[RED, BLUE].concat());
    let image = assets.load("red_blue.png");
    let mut frame = gpu.frame(config());

    // 16×8 pixels on the screen, from (24, 12).
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(image, WorldPos::ZERO).with_scale(8.0));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(24, 16), LIT_RED);
    assert_eq!(pixels.at(39, 16), LIT_BLUE);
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
    let mut frame = gpu.frame(config());

    // Each frame is drawn as a 4×4 sprite, centred on the camera, as a whole 4×4 image is.
    for (x, color) in [(0, LIT_RED), (4, LIT_BLUE)] {
        let mut world = world(WorldPos::ZERO);
        world.spawn(Sprite::new(sheet, WorldPos::ZERO).with_region(Region::new(x, 0, 4, 4)));
        let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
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
    let mut frame = gpu.frame(config());

    // A screen 1.5 times the reference resolution, and a scale that is not a whole number: the
    // filtering mixes the texels of each frame with their neighbours.
    let target = (96, 48);
    for (x, color, other) in [(0, LIT_RED, LIT_BLUE), (4, LIT_BLUE, LIT_RED)] {
        let mut world = world(WorldPos::ZERO);
        world.spawn(
            Sprite::new(sheet, WorldPos::ZERO)
                .with_region(Region::new(x, 0, 4, 4))
                .with_scale(2.5),
        );
        let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, target);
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
    let mut frame = gpu.frame(config());

    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(sheet, WorldPos::ZERO).with_region(Region::new(6, 0, 4, 4)));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), BACKGROUND);
}

#[test]
fn nothing_but_the_background_without_camera_or_loaded_image() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    let red = assets.load("red.png");
    let missing = assets.assets.load("missing.png");
    let mut frame = gpu.frame(RenderConfig {
        clear_color: [10, 20, 30],
        ..config()
    });

    let mut world = World::new();
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), [10, 20, 30, 255]);

    let mut world = self::world(WorldPos::ZERO);
    world.spawn(Sprite::new(missing, WorldPos::ZERO));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), [10, 20, 30, 255]);
}

#[test]
fn reloaded_image_is_drawn_in_its_new_version() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("sprite.png", 4, 4, RED);
    let image = assets.load("sprite.png");
    let mut frame = gpu.frame(config());
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(image, WorldPos::ZERO));
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), LIT_RED);

    // Larger, to check that the new size is drawn too.
    assets.write("sprite.png", 6, 6, BLUE);
    assets.wait_reload();
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.row(13, 28..36), {
        let mut row = vec![LIT_BLUE; 8];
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
    let mut frame = gpu.frame(config());

    // The red sprite has a position, at the centre of the target; the blue one has none, and
    // would be drawn around the pixel (40, 20).
    let mut world = world(WorldPos::ZERO);
    world.spawn((
        Position::new(WorldPos::ZERO),
        Sprite::new(red, WorldPos::ZERO),
    ));
    world.spawn(Sprite::new(blue, WorldPos::new(1.0, 0.0, 0.0)));
    index_positions(&mut world);
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), LIT_RED);
    assert_eq!(pixels.at(40, 20), BACKGROUND);

    // Without an index, every sprite is looked at.
    world.remove_resource::<SpatialIndex>();
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(32, 16), LIT_RED);
    assert_eq!(pixels.at(40, 20), LIT_BLUE);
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
    let mut frame = gpu.frame(config());
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    for y in [0, 16, 31] {
        assert_eq!(pixels.at(32, y), LIT_RED, "row {y}");
    }

    // A reach shorter than the wall leaves its position out of the area the index is asked for.
    let mut frame = gpu.frame(RenderConfig {
        sprite_reach: 4.0,
        ..config()
    });
    let pixels = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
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
    let mut frame = gpu.frame(config());

    // The sprite covers the pixels (30, 14) to (33, 17). The line goes from (32, 16) to (48, 16),
    // 2 pixels wide, and 1 pixel further at each end: the pixels (31, 15) to (48, 16).
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    let line = [line_to_the_right(BLUE)];
    let pixels = gpu.draw_with_lines(&mut frame, &line, &mut world, &assets.assets, REFERENCE);
    assert_eq!(
        pixels.row(15, 29..34),
        [BACKGROUND, LIT_RED, BLUE, BLUE, BLUE]
    );
    assert_eq!(pixels.row(16, 47..50), [BLUE, BLUE, BACKGROUND]);
    assert_eq!(pixels.at(40, 14), BACKGROUND);
    assert_eq!(pixels.at(40, 17), BACKGROUND);
    assert_eq!(pixels.at(33, 14), LIT_RED);
    assert_eq!(pixels.at(33, 17), LIT_RED);
}

#[test]
fn semi_transparent_line_is_blended_over_the_sprites() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    assets.write("red.png", 4, 4, RED);
    let red = assets.load("red.png");
    let mut frame = gpu.frame(config());

    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(red, WorldPos::ZERO));
    let line = [line_to_the_right(HALF_BLUE)];
    let pixels = gpu.draw_with_lines(&mut frame, &line, &mut world, &assets.assets, REFERENCE);
    let [r, g, b, _] = pixels.at(33, 15);
    assert!(
        r > MIXED && b > MIXED && g <= LIT_RED[1],
        "{:?}",
        pixels.at(33, 15)
    );
}

#[test]
fn line_width_follows_the_scale_of_the_screen() {
    let gpu = Gpu::shared();
    let assets = TestAssets::new();
    let mut frame = gpu.frame(config());

    // Twice the reference resolution: the line goes from (64, 32) to (96, 32), 4 pixels wide.
    let mut world = world(WorldPos::ZERO);
    let line = [line_to_the_right(BLUE)];
    let pixels = gpu.draw_with_lines(&mut frame, &line, &mut world, &assets.assets, (128, 64));
    let column: Vec<_> = (29..35).map(|y| pixels.at(80, y)).collect();
    assert_eq!(column, [BACKGROUND, BLUE, BLUE, BLUE, BLUE, BACKGROUND]);
}

#[test]
fn without_a_camera_no_line_is_drawn() {
    let gpu = Gpu::shared();
    let assets = TestAssets::new();
    let mut frame = gpu.frame(config());

    let mut world = World::new();
    let line = [line_to_the_right(BLUE)];
    let pixels = gpu.draw_with_lines(&mut frame, &line, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(40, 15), BACKGROUND);
    assert_eq!(pixels.at(40, 16), BACKGROUND);
}

/// The Khronos PBR Neutral tonemapper on linear values, as `tonemap.wgsl` computes it.
fn pbr_neutral(color: [f64; 3]) -> [f64; 3] {
    const TOE_OFFSET: f64 = 0.04;
    const START_COMPRESSION: f64 = 0.8 - TOE_OFFSET;
    const DESATURATION: f64 = 0.15;
    let darkest = color.into_iter().fold(f64::INFINITY, f64::min);
    let offset = if darkest < 2.0 * TOE_OFFSET {
        darkest - darkest * darkest / (4.0 * TOE_OFFSET)
    } else {
        TOE_OFFSET
    };
    let color = color.map(|channel| channel - offset);
    let peak = color.into_iter().fold(0.0, f64::max);
    if peak < START_COMPRESSION {
        return color;
    }
    let shoulder = 1.0 - START_COMPRESSION;
    let new_peak = 1.0 - shoulder * shoulder / (peak + shoulder - START_COMPRESSION);
    let fade = 1.0 - 1.0 / (DESATURATION * (peak - new_peak) + 1.0);
    color.map(|channel| {
        let compressed = channel * new_peak / peak;
        compressed + (new_peak - compressed) * fade
    })
}

/// The sRGB channel of a linear value from 0 to 1, as an sRGB target stores it.
fn linear_to_srgb(value: f64) -> u8 {
    let encoded = if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a value from 0 to 1 times 255, rounded, fits in a `u8`"
    )]
    let channel = (encoded * 255.0).round() as u8;
    channel
}

/// The pixel the tonemapping draws for the linear colour `color`, by the formula.
fn tonemapped(color: [f64; 3]) -> [u8; 4] {
    let [r, g, b] = pbr_neutral(color).map(linear_to_srgb);
    [r, g, b, u8::MAX]
}

/// Checks that each channel of `drawn` is at most 1 away from `expected`: the GPU rounds the
/// half floats of the HDR target and the sRGB curve its own way.
fn assert_close(drawn: [u8; 4], expected: [u8; 4], what: &str) {
    for (channel, (d, e)) in drawn.into_iter().zip(expected).enumerate() {
        assert!(
            d.abs_diff(e) <= 1,
            "{what}: drew {drawn:?}, expected {expected:?}, channel {channel}"
        );
    }
}

#[test]
fn brighter_colours_are_compressed_and_keep_their_hue() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    let colors = [[255, 255, 255, 255], [255, 0, 0, 255], [240, 200, 60, 255]];
    assets.write_pixels("bright.png", 3, 1, &colors.concat());
    let bright = assets.load("bright.png");
    let mut frame = gpu.frame(config());

    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(bright, WorldPos::ZERO).with_anchor(Vec2::ZERO));
    let drawn = gpu.draw(&mut frame, &mut world, &assets.assets, REFERENCE);
    for (x, [r, g, b, _]) in (32..).zip(colors) {
        let expected = tonemapped(lighting::lit_by_default([r, g, b]));
        assert_close(drawn.at(x, 16), expected, "pixel {x}");
    }
    // White is drawn below white, and red stays the brightest channel of the red pixel.
    assert_eq!(drawn.at(32, 16), [240, 240, 240, 255]);
    let [r, g, b, _] = drawn.at(33, 16);
    assert!(r > g && g == b, "{:?}", drawn.at(33, 16));
}

#[test]
fn hdr_colours_above_one_are_tonemapped_without_clipping() {
    let gpu = Gpu::shared();
    let mut tonemap = gpu.tonemap_pass();
    let greys = [
        0.0, 0.01, 0.25, 0.5, 0.75, 0.8, 1.0, 1.5, 2.0, 4.0, 16.0, 256.0, 65_504.0,
    ];
    let colors = [
        [4.0, 2.0, 1.0],
        [8.0, 0.0, 0.0],
        [0.9, 0.1, 0.1],
        [0.2, 3.0, 0.5],
    ];
    let values: Vec<[f64; 3]> = greys.iter().map(|&v| [v; 3]).chain(colors).collect();
    let drawn = gpu.tonemap(&mut tonemap, &values);

    for (value, pixel) in values.iter().zip(&drawn) {
        assert_close(*pixel, tonemapped(*value), &format!("{value:?}"));
    }
    // The greys grow with the value, and the values above 1 stay apart up to 4.
    for pair in drawn[..greys.len()].windows(2) {
        assert!(pair[0][0] <= pair[1][0], "{drawn:?}");
    }
    let at = |value: f64| {
        drawn[greys
            .iter()
            .position(|v| v.total_cmp(&value).is_eq())
            .unwrap()][0]
    };
    assert!(
        at(1.0) < at(1.5) && at(1.5) < at(2.0) && at(2.0) < at(4.0),
        "{drawn:?}"
    );
    assert!(at(4.0) < u8::MAX, "{drawn:?}");
    // A colour keeps the order of its channels.
    let [r, g, b, _] = drawn[greys.len()];
    assert!(r > g && g > b, "{:?}", drawn[greys.len()]);
}

#[test]
fn hdr_colours_beyond_the_largest_half_float_are_tonemapped_as_it() {
    let gpu = Gpu::shared();
    let mut tonemap = gpu.tonemap_pass();
    // Infinite channels, and a value beyond the largest half float, which the HDR target holds as
    // an infinite one.
    let values = [
        [f64::INFINITY; 3],
        [f64::INFINITY, 1.0, 0.2],
        [f64::INFINITY, f64::INFINITY, 0.0],
        [1e6; 3],
    ];
    let drawn = gpu.tonemap(&mut tonemap, &values);

    for (value, pixel) in values.iter().zip(&drawn) {
        let largest = value.map(|channel| channel.min(65_504.0));
        assert_close(*pixel, tonemapped(largest), &format!("{value:?}"));
        // The brightest light is shown as the brightest colour, not as black.
        assert!(
            pixel[..3].iter().all(|&channel| channel >= 250),
            "{value:?}: {pixel:?}"
        );
    }
}

#[test]
fn line_keeps_its_colour_over_the_tonemapped_sprites() {
    let gpu = Gpu::shared();
    let mut assets = TestAssets::new();
    let white = [255, 255, 255, 255];
    assets.write("white.png", 4, 4, white);
    let image = assets.load("white.png");
    let mut frame = gpu.frame(config());

    // The line crosses the sprite on the row 15, from the pixel 31; the sprite covers the rows
    // 14 to 17, and the columns 30 to 33.
    let mut world = world(WorldPos::ZERO);
    world.spawn(Sprite::new(image, WorldPos::ZERO));
    let line = [line_to_the_right(white)];
    let pixels = gpu.draw_with_lines(&mut frame, &line, &mut world, &assets.assets, REFERENCE);
    assert_eq!(pixels.at(33, 15), white);
    assert_eq!(pixels.at(40, 16), white);
    assert_eq!(pixels.at(33, 17), [240, 240, 240, 255]);
}
