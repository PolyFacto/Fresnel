//! Draws an isometric floor of tiles and a character walking around it, through a camera, and
//! the outline of the floor over them.
//!
//! Checks the renderer by hand on a real display: run it with
//! `cargo run -p fresnel_render --example sprites`, as described in
//! `docs/engine/procedures/render.md`, then:
//!
//! - the floor never hides the character, which stands on it, wherever it walks;
//! - the yellow outline of the floor is drawn over the tiles and over the character, and grows
//!   thicker with the window, as the sprites grow larger;
//! - resize the window: the reference resolution stays fitted, and the other dimension shows
//!   more of the floor;
//! - edit `tile.png` or `character.png`, in the folder the example prints: the sprites are drawn
//!   in their new version;
//! - `Escape` or the close button quits.
//!
//! The images are drawn by the example itself, into the `fresnel_render_example` folder of the
//! temporary folder of the system, along with the log file.

use std::f32::consts::TAU;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use fresnel_assets::{AssetConfig, Assets, Image};
use fresnel_ecs::World;
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{IsoProjection, Vec2, WorldPos};
use fresnel_platform::{Event, Key, Platform, WindowConfig};
use fresnel_render::{Camera, Line, Orientation, Placement, RenderConfig, Renderer, Sprite};

// The sizes are `u16` and `i16`, which convert to `f32` exactly.
const WINDOW_WIDTH: u32 = 1280;
const WINDOW_HEIGHT: u32 = 720;

/// Tiles of 128×64 reference pixels, and 64 pixels per unit of height.
const TILE_WIDTH_PX: u16 = 128;
const TILE_HEIGHT_PX: u16 = 64;
const HEIGHT_PX_PER_UNIT: f32 = 64.0;
/// The floor covers this many tiles along `x` and along `y`.
const FLOOR_TILES: i16 = 12;

const CHARACTER_WIDTH_PX: u16 = 48;
const CHARACTER_HEIGHT_PX: u16 = 96;
/// The radius of the circle the character walks, in tiles.
const WALK_RADIUS_TILES: f32 = 4.0;
/// The time the character takes to walk the circle once.
const WALK_PERIOD_S: f32 = 8.0;

/// sRGB colours of the images: red, green, blue and alpha.
const TILE_COLOR: [u8; 4] = [86, 140, 74, 255];
const TILE_EDGE_COLOR: [u8; 4] = [58, 99, 50, 255];
const CHARACTER_COLOR: [u8; 4] = [201, 72, 58, 255];
const CLEAR_COLOR: [u8; 3] = [24, 28, 36];
const OUTLINE_COLOR: [u8; 4] = [240, 200, 60, 255];
const TRANSPARENT: [u8; 4] = [0, 0, 0, 0];
/// How far from the edge of a tile its darker border goes, as a fraction of the half diagonal.
const TILE_EDGE: f32 = 0.92;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::temp_dir().join("fresnel_render_example");
    std::fs::create_dir_all(&folder)?;
    let mut log = fresnel_log::Config::new(&folder, "sprites", env!("CARGO_PKG_VERSION"));
    // The debug messages of wgpu would hide those of the example.
    log.max_level = fresnel_log::LevelFilter::Info;
    fresnel_log::init(log)?;
    write_tile(&folder.join("tile.png"))?;
    write_character(&folder.join("character.png"))?;
    println!(
        "images in {}: edit them to see them reload",
        folder.display()
    );

    let mut platform = Platform::new()?;
    let window = platform.create_window(&WindowConfig::new(
        "fresnel_render",
        WINDOW_WIDTH,
        WINDOW_HEIGHT,
    ))?;
    let projection = IsoProjection::new(size(TILE_WIDTH_PX, TILE_HEIGHT_PX), HEIGHT_PX_PER_UNIT);
    let mut renderer = Renderer::new(
        &window,
        RenderConfig {
            clear_color: CLEAR_COLOR,
            ..RenderConfig::new(projection)
        },
    )?;

    let jobs = Arc::new(JobSystem::new(JobConfig::default())?);
    let mut assets = Assets::new(jobs, AssetConfig::new(&folder))?;
    let tile = assets.load::<Image>("tile.png");
    let character_image = assets.load::<Image>("character.png");

    let mut world = World::new();
    let centre = f32::midpoint(0.0, f32::from(FLOOR_TILES));
    world.spawn(Camera::new(WorldPos::new(centre, centre, 0.0)));
    for x in 0..FLOOR_TILES {
        for y in 0..FLOOR_TILES {
            world.spawn(
                Sprite::new(tile, Placement::grid(i32::from(x), i32::from(y), 0))
                    .with_orientation(Orientation::Flat),
            );
        }
    }
    // The tiles lie on the ground, centred on their tile; the character stands on its feet, the
    // lowest point of its image.
    let character = world.spawn(
        Sprite::new(character_image, WorldPos::new(centre, centre, 0.0))
            .with_anchor(Vec2::new(0.5, 1.0)),
    );

    let outline = floor_outline();
    let start = Instant::now();
    let mut events = Vec::new();
    loop {
        platform.poll_events(&mut events);
        for event in &events {
            match *event {
                Event::Quit
                | Event::CloseRequested { .. }
                | Event::KeyPressed {
                    key: Key::Escape, ..
                } => return Ok(()),
                _ => {}
            }
        }
        assets.update();

        let angle = start.elapsed().as_secs_f32() / WALK_PERIOD_S * TAU;
        let position = WorldPos::new(
            centre + WALK_RADIUS_TILES * angle.cos(),
            centre + WALK_RADIUS_TILES * angle.sin(),
            0.0,
        );
        if let Some(sprite) = world.get_mut::<Sprite>(character) {
            sprite.placement = Placement::Free(position);
        }
        renderer.render(&mut world, &assets, &outline);
    }
}

/// The lines around the floor, on the ground.
fn floor_outline() -> [Line; 4] {
    let side = f32::from(FLOOR_TILES);
    let corners = [
        WorldPos::ZERO,
        WorldPos::new(side, 0.0, 0.0),
        WorldPos::new(side, side, 0.0),
        WorldPos::new(0.0, side, 0.0),
    ];
    std::array::from_fn(|index| {
        let next = corners[(index + 1) % corners.len()];
        Line::new(corners[index], next, OUTLINE_COLOR)
    })
}

/// Draws a tile: a diamond as wide and as high as a tile, with a darker border.
fn write_tile(path: &Path) -> std::io::Result<()> {
    let half = size(TILE_WIDTH_PX, TILE_HEIGHT_PX) / 2.0;
    write_image(path, TILE_WIDTH_PX, TILE_HEIGHT_PX, |pixel| {
        // 1.0 on the edge of the diamond, 0.0 at its centre.
        let distance = ((pixel - half) / half).abs().element_sum();
        if distance > 1.0 {
            TRANSPARENT
        } else if distance > TILE_EDGE {
            TILE_EDGE_COLOR
        } else {
            TILE_COLOR
        }
    })
}

/// Draws a character: an ellipse filling the image.
fn write_character(path: &Path) -> std::io::Result<()> {
    let half = size(CHARACTER_WIDTH_PX, CHARACTER_HEIGHT_PX) / 2.0;
    write_image(path, CHARACTER_WIDTH_PX, CHARACTER_HEIGHT_PX, |pixel| {
        if ((pixel - half) / half).length_squared() > 1.0 {
            TRANSPARENT
        } else {
            CHARACTER_COLOR
        }
    })
}

/// Writes a PNG image of `width` by `height` pixels, each pixel coloured by `color` from the
/// position of its centre.
fn write_image(
    path: &Path,
    width: u16,
    height: u16,
    color: impl Fn(Vec2) -> [u8; 4],
) -> std::io::Result<()> {
    let pixels: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| color(size(x, y) + Vec2::splat(0.5)))
        .collect();
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, u32::from(width), u32::from(height));
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    std::fs::write(path, bytes)
}

/// A size in pixels, as a vector.
fn size(width: u16, height: u16) -> Vec2 {
    Vec2::new(f32::from(width), f32::from(height))
}
