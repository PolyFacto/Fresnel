//! Light stress demo: thousands of colored point lights, the sparks, flying through the hall of the test scene at
//! night, to show and measure tiled light culling (docs/architecture/rendering.md#light-culling). Each pixel pays
//! only for the sparks whose light reaches it. With `--spots`, the sparks are spot lights shining down, in cones of
//! 120°; with `--areas`, area lights of 30 × 30 cm lit underneath: what they cost next to point lights.
//!
//! Render and pack the test scene's props first, as `examples/test_scene/main.rs` explains. Then run
//! `cargo run -p fresnel_platform --example light_stress --release --features profiling,dev [-- <content
//! directory>] [--sparks=<count>] [--size=<width>x<height>] [--spots | --areas] [--measure]`: 1,024 sparks by
//! default, in a 1280×720 window (logical pixels); `--measure` starts the measurement series at once.
//!
//! | Key | Does |
//! |---|---|
//! | 1 to 5 | Replaces the sparks with 256, 1,024, 4,096, 16,384 or 65,536 |
//! | U | Switches light culling off (every pixel pays for every spark) and on: the picture must not change |
//! | F4 | Shows the lights per tile (the debug view after the light alone), then the G-buffer's layers |
//! | M | Measures 256 to 65,536 sparks, culled and not, then the bloom at a quarter resolution and off, FXAA, TAA and no anti-aliasing, and logs the figures (about a minute and a half) |
//! | V | Switches VSync: off at startup, to measure how fast frames can go |
//! | F3 | Shows the profiling overlay |
//!
//! Beyond `LightCulling`'s limits (4,096 sparks in view, 256 lights in a tile), the brightest are kept, with a
//! warning: at 16,384 sparks the dimmest go out, and the heat map shows magenta tiles. The figures recorded are in
//! `docs/performance.md`.

#[path = "../test_content/content.rs"]
mod content;
mod controls;
#[path = "../test_content/frame_samples.rs"]
mod frame_samples;
#[path = "../test_scene/hall.rs"]
mod hall;
mod measure;
#[path = "../test_content/props.rs"]
mod props;
#[path = "../test_content/series.rs"]
mod series;
mod sparks;

use std::error::Error;

use fresnel_app::{App, AppSettings};
use fresnel_assets::{Assets, PackedSprite, ProjectSettings};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_jobs::JobSystem;
use fresnel_platform::{FramePacing, WindowSettings};
use fresnel_render::{AmbientLight, Bloom, Camera, ClearColor, Color, PostProcess, RenderQuality};
use fresnel_volumes::{Volume, VolumeShape};

use controls::SparkOrder;
use measure::Series;
use sparks::SparkLights;

/// Seed of the sparks: the same at every run, so that runs compare.
const SEED: u64 = 0x5EED;
/// The content directory when the command line does not give one: the test scene's.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/test_scene/content"
);
/// Sparks when the command line does not say.
const DEFAULT_SPARKS: u32 = 1_024;
/// The command line's flags.
const SPARKS_FLAG: &str = "--sparks=";
const SIZE_FLAG: &str = "--size=";
const MEASURE_FLAG: &str = "--measure";
const SPOTS_FLAG: &str = "--spots";
const AREAS_FLAG: &str = "--areas";
/// A moonless night: a faint blue sky, so that the sparks light the hall.
const NIGHT: AmbientLight = AmbientLight {
    sky: Color::new(0.3, 0.4, 0.7),
    ground: Color::new(0.2, 0.2, 0.2),
    illuminance_lux: 0.5,
};
/// The exposure of the night, at ISO 100.
const NIGHT_EV100: f32 = 1.5;
/// VSync off and no frame rate limit: frames go as fast as the machine can make them.
const UNPACED: FramePacing = FramePacing {
    is_vsync_enabled: false,
    max_frame_rate: None,
};

/// What the command line asks for.
struct Options {
    sparks: u32,
    /// The window's size, logical pixels.
    size: (u32, u32),
    is_measuring: bool,
    lights: SparkLights,
}

impl Options {
    fn from_args() -> Result<Self, Box<dyn Error>> {
        let mut options = Self {
            sparks: DEFAULT_SPARKS,
            size: (
                WindowSettings::DEFAULT_WIDTH,
                WindowSettings::DEFAULT_HEIGHT,
            ),
            is_measuring: false,
            lights: SparkLights::Point,
        };
        for arg in std::env::args().skip(1) {
            if let Some(count) = arg.strip_prefix(SPARKS_FLAG) {
                options.sparks = count.parse()?;
            } else if let Some(size) = arg.strip_prefix(SIZE_FLAG) {
                let (width, height) = size.split_once('x').ok_or("--size=<width>x<height>")?;
                options.size = (width.parse()?, height.parse()?);
            } else if arg == MEASURE_FLAG {
                options.is_measuring = true;
            } else if arg == SPOTS_FLAG {
                options.lights = SparkLights::Spot;
            } else if arg == AREAS_FLAG {
                options.lights = SparkLights::Area;
            }
        }
        Ok(options)
    }
}

fn add_systems(app: &mut App) {
    let (schedule, world) = app.input_mut();
    let stage = schedule.add_stage("demo.input");
    schedule.add_system(world, stage, "demo.send_order", controls::send_order);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.controls", controls::control);
    schedule.add_system(world, stage, "demo.measure", measure::measure);
}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let options = Options::from_args()?;
    let settings = ProjectSettings::load(content::PROJECT_FILE)?;
    let content = content::mount(DEFAULT_CONTENT_DIR, "examples/test_scene/main.rs")?;
    let mut sprites = Assets::<PackedSprite>::new();
    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    hall::spawn(&mut app, &mut sprites, &content)?;
    sparks::add(&mut app, options.sparks);
    fresnel_input::add_actions(&mut app, controls::bindings());
    add_systems(&mut app);
    let world = app.world_mut();
    world.insert_resource(options.lights);
    world.spawn((NIGHT,));
    world.spawn((
        Volume::new(VolumeShape::Everywhere),
        PostProcess::with_exposure(NIGHT_EV100),
    ));
    world.insert_resource(Camera {
        view_height: hall::VIEW_HEIGHT_M,
        ..Camera::for_project(&settings)
    });
    world.insert_resource(ClearColor(hall::BACKGROUND));
    world.insert_resource(RenderQuality::default());
    world.insert_resource(Bloom::default());
    world.insert_resource(SparkOrder::default());
    let mut series = Series::default();
    if options.is_measuring {
        series.start();
    }
    world.insert_resource(series);
    world.insert_resource(content);
    world.insert_resource(sprites);
    world.insert_resource(settings);

    info!(
        "{} sparks ({:?} lights) over the test scene's hall, {UNPACED}",
        options.sparks, options.lights
    );
    let window = WindowSettings {
        width: options.size.0,
        height: options.size.1,
        pacing: UNPACED,
        ..WindowSettings::new("Fresnel light stress demo")
    };
    fresnel_platform::run(&mut app, &jobs, window)?;
    Ok(())
}
