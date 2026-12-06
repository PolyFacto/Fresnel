//! Shows emitters of every kind on an isometric floor: a fountain of sparks circling a pillar,
//! smoke rising from a chimney, a cloud of magic, and bursts of sparks on demand.
//!
//! Checks the particles by hand on a real display: run it with
//! `cargo run -p fresnel_particles --example particles`, as described in
//! `docs/engine/procedures/particles.md`, then:
//!
//! - the sparks, added to what is behind them, glow brighter where they overlap, fall under
//!   gravity, and are hidden by the pillar while the fountain passes behind it;
//! - the smoke, blended by its opacity, rises, grows, turns and fades out;
//! - the magic drifts slowly around its centre, slowed by its drag;
//! - `Space` bursts 300 sparks at the centre of the floor;
//! - `Escape` or the close button quits.
//!
//! The images are drawn by the example itself, into the `fresnel_particles_example` folder of
//! the temporary folder of the system, along with the log file.

use std::f32::consts::TAU;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fresnel_assets::{AssetConfig, Assets, Handle, Image};
use fresnel_ecs::{Entity, Jobs, Query, Res, ResMut, Resource, Schedule, World};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{IsoProjection, Vec2, Vec3, WorldPos};
use fresnel_particles::{Emitter, simulate_particles};
use fresnel_platform::{Event, Key, Platform, WindowConfig};
use fresnel_render::{
    Blend, Camera, Orientation, Particles, Placement, RenderConfig, Renderer, Sprite,
};

// The sizes are `u16` and `i16`, which convert to `f32` exactly.
const WINDOW_WIDTH: u32 = 1280;
const WINDOW_HEIGHT: u32 = 720;

/// Tiles of 128×64 reference pixels, and 64 pixels per unit of height.
const TILE_WIDTH_PX: u16 = 128;
const TILE_HEIGHT_PX: u16 = 64;
const HEIGHT_PX_PER_UNIT: f32 = 64.0;
/// The floor covers this many tiles along `x` and along `y`.
const FLOOR_TILES: i16 = 10;

const PILLAR_WIDTH_PX: u16 = 48;
const PILLAR_HEIGHT_PX: u16 = 192;
const SPARK_SIZE_PX: u16 = 32;
const PUFF_SIZE_PX: u16 = 64;

/// The radius of the circle the fountain of sparks follows around the pillar, in tiles.
const FOUNTAIN_RADIUS_TILES: f32 = 2.0;
/// The time the fountain takes to go around the pillar once.
const FOUNTAIN_PERIOD_S: f32 = 6.0;
/// The sparks burst by `Space`.
const BURST_SPARKS: u32 = 300;

/// sRGB colours of the images: red, green, blue and alpha.
const TILE_COLOR: [u8; 4] = [62, 66, 78, 255];
const TILE_EDGE_COLOR: [u8; 4] = [44, 47, 56, 255];
const PILLAR_COLOR: [u8; 4] = [150, 132, 110, 255];
const CLEAR_COLOR: [u8; 3] = [12, 14, 20];
const TRANSPARENT: [u8; 4] = [0, 0, 0, 0];
/// How far from the edge of a tile its darker border goes, as a fraction of the half diagonal.
const TILE_EDGE: f32 = 0.92;

/// The gravity of the sparks, in tiles per second squared.
const GRAVITY: f32 = -9.0;

/// What the system of the particles needs besides the emitters: the time of the frame and the
/// projection the particles are sorted by.
struct Frame {
    delta: Duration,
    projection: IsoProjection,
}
impl Resource for Frame {}

/// The system of the frame schedule that simulates the particles, on the job system of the
/// schedule.
fn simulate(
    mut emitters: Query<&mut Emitter>,
    mut particles: ResMut<Particles>,
    jobs: Jobs,
    frame: Res<Frame>,
) {
    simulate_particles(
        &mut emitters,
        &mut particles,
        &jobs,
        &frame.projection,
        frame.delta,
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::temp_dir().join("fresnel_particles_example");
    std::fs::create_dir_all(&folder)?;
    let mut log = fresnel_log::Config::new(&folder, "particles", env!("CARGO_PKG_VERSION"));
    // The debug messages of wgpu would hide those of the example.
    log.max_level = fresnel_log::LevelFilter::Info;
    fresnel_log::init(log)?;
    write_tile(&folder.join("tile.png"))?;
    write_pillar(&folder.join("pillar.png"))?;
    write_dot(&folder.join("spark.png"), SPARK_SIZE_PX)?;
    write_dot(&folder.join("puff.png"), PUFF_SIZE_PX)?;
    println!("images and log in {}", folder.display());

    let mut platform = Platform::new()?;
    let window = platform.create_window(&WindowConfig::new(
        "fresnel_particles",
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
    let mut assets = Assets::new(Arc::clone(&jobs), AssetConfig::new(&folder))?;
    let tile = assets.load::<Image>("tile.png");
    let pillar = assets.load::<Image>("pillar.png");
    let spark = assets.load::<Image>("spark.png");
    let puff = assets.load::<Image>("puff.png");

    let mut world = World::new();
    world.insert_resource(Particles::new());
    world.insert_resource(Frame {
        delta: Duration::ZERO,
        projection,
    });
    let centre = f32::midpoint(0.0, f32::from(FLOOR_TILES));
    let middle = WorldPos::new(centre, centre, 0.0);
    world.spawn(Camera::new(middle));
    for x in 0..FLOOR_TILES {
        for y in 0..FLOOR_TILES {
            world.spawn(
                Sprite::new(tile, Placement::grid(i32::from(x), i32::from(y), 0))
                    .with_orientation(Orientation::Flat),
            );
        }
    }
    world.spawn(Sprite::new(pillar, middle).with_anchor(Vec2::new(0.5, 1.0)));

    let (fountain, bursts) = spawn_emitters(&mut world, spark, puff, centre);

    let mut frame = Schedule::new();
    frame.add_system(simulate);
    let start = Instant::now();
    let mut previous = start;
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
                Event::KeyPressed {
                    key: Key::Space,
                    repeat: false,
                } => {
                    if let Some(emitter) = world.get_mut::<Emitter>(bursts) {
                        emitter.burst(BURST_SPARKS);
                    }
                }
                _ => {}
            }
        }
        assets.update();

        let now = Instant::now();
        if let Some(frame) = world.resource_mut::<Frame>() {
            frame.delta = now - previous;
        }
        previous = now;
        let angle = (now - start).as_secs_f32() / FOUNTAIN_PERIOD_S * TAU;
        if let Some(emitter) = world.get_mut::<Emitter>(fountain) {
            emitter.position = WorldPos::new(
                centre + FOUNTAIN_RADIUS_TILES * angle.cos(),
                centre + FOUNTAIN_RADIUS_TILES * angle.sin(),
                0.0,
            );
        }
        frame.run(&mut world, &jobs);
        renderer.render(&mut world, &assets, &[]);
    }
}

/// The emitters of the example, around the floor whose centre is at `centre` on `x` and `y`:
/// returns the fountain, which the example moves, and the emitter of the bursts.
fn spawn_emitters(
    world: &mut World,
    spark: Handle<Image>,
    puff: Handle<Image>,
    centre: f32,
) -> (Entity, Entity) {
    let fountain = world.spawn(
        Emitter::new(spark)
            .with_blend(Blend::Additive)
            .with_rate(250.0)
            .with_max_particles(2_000)
            .with_lifetime(0.8, 1.4)
            .with_velocity(Vec3::new(0.0, 0.0, 5.0), Vec3::new(1.2, 1.2, 1.0))
            .with_acceleration(Vec3::new(0.0, 0.0, GRAVITY))
            .with_size(20.0, 6.0)
            .with_color([6.0, 2.6, 0.8, 1.0], [2.0, 0.3, 0.05, 0.0]),
    );
    let chimney = WorldPos::new(centre + 3.0, centre - 3.0, 0.2);
    world.spawn(
        Emitter::new(puff)
            .with_position(chimney)
            .with_rate(12.0)
            .with_lifetime(3.0, 4.5)
            .with_spawn_radius(0.2)
            .with_velocity(Vec3::new(0.3, 0.1, 0.8), Vec3::new(0.15, 0.15, 0.2))
            .with_acceleration(Vec3::new(0.0, 0.0, 0.2))
            .with_drag(0.3)
            .with_rotation(0.0, TAU)
            .with_spin(-0.6, 0.6)
            .with_size(40.0, 140.0)
            .with_color([0.35, 0.35, 0.38, 0.8], [0.6, 0.6, 0.62, 0.0]),
    );
    let well = WorldPos::new(centre - 3.0, centre + 3.0, 0.8);
    world.spawn(
        Emitter::new(spark)
            .with_position(well)
            .with_blend(Blend::Additive)
            .with_rate(80.0)
            .with_lifetime(1.5, 2.5)
            .with_spawn_radius(0.8)
            .with_velocity(Vec3::ZERO, Vec3::splat(0.8))
            .with_drag(1.5)
            .with_size(10.0, 26.0)
            .with_color([0.3, 0.8, 3.0, 0.0], [0.6, 0.2, 2.0, 1.0]),
    );
    let bursts = world.spawn(
        Emitter::new(spark)
            .with_position(WorldPos::new(centre, centre, 1.0))
            .with_blend(Blend::Additive)
            .with_rate(0.0)
            .with_lifetime(0.6, 1.2)
            .with_velocity(Vec3::ZERO, Vec3::new(6.0, 6.0, 6.0))
            .with_acceleration(Vec3::new(0.0, 0.0, GRAVITY))
            .with_drag(1.0)
            .with_size(16.0, 4.0)
            .with_color([3.0, 3.0, 2.0, 1.0], [3.0, 1.0, 0.2, 0.0]),
    );
    (fountain, bursts)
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

/// Draws a pillar: a rectangle filling the image.
fn write_pillar(path: &Path) -> std::io::Result<()> {
    write_image(path, PILLAR_WIDTH_PX, PILLAR_HEIGHT_PX, |_| PILLAR_COLOR)
}

/// Draws a white dot of `side` pixels, opaque at its centre and fading to transparent at its
/// edge, which the emitters tint.
fn write_dot(path: &Path, side: u16) -> std::io::Result<()> {
    let half = size(side, side) / 2.0;
    write_image(path, side, side, |pixel| {
        let distance = ((pixel - half) / half).length().min(1.0);
        let falloff = (1.0 - distance) * (1.0 - distance);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the opacity is between 0 and 255"
        )]
        let alpha = (falloff * f32::from(u8::MAX)).round() as u8;
        [u8::MAX, u8::MAX, u8::MAX, alpha]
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
