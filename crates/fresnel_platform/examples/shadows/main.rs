//! Shadows demo: a bench to judge the shadows (docs/architecture/rendering.md#shadows). Casters of every kind the
//! test scene has stand on a floor (pillars, barrels, a brazier, the metal ball on its pedestal), the test model
//! walks past the central pillar, and a lamp hangs in the air.
//!
//! By day the sun casts the shadows; by night the brazier's fire and the lamp do, under a faint moon. L switches
//! between them, the left and right arrows turn the sun by 15°, the up and down arrows raise or lower it by 5°;
//! H turns the shadows off or on, K goes to the next count of depths read along each way, O to the next count of
//! lights casting shadows at once, J to the other resolution; W A S D (Z Q S D) pan the camera; M measures what the
//! shadows cost at each preset's settings (or `--measure`, at start), VSync off, and logs a Markdown table
//! (docs/performance.md). Each change is logged. With the `dev` feature, F4 shows the light alone, then the
//! shadows of each light in its own color, then the thickness of what casts them, among the other debug views
//! (docs/architecture/rendering.md#debug-view).
//!
//! Every caster must cast a shadow on the floor, away from the light, touching its foot; the walking model's
//! shadow must follow its legs, and the central pillar's shadow stay whole while the model passes in front of the
//! pillar; pixels lit before must stay lit (no speckles, no dark lines along the floor's joints). Known limits, by
//! design: what lies out of the screen casts nothing (pan down with S until the near pillar leaves the view: its
//! shadow vanishes), and what lies between a caster's front and its back counts as
//! filled (the hollow of the brazier's bowl). Shadow edges must be smooth, without grain, and thin casters (the
//! brazier's legs) must not flicker as the sun moves or the camera pans.
//!
//! Content as the test scene's (commands at the top of `examples/test_scene/main.rs`). Run
//! `cargo run -p fresnel_platform --example shadows --release --features dev,profiling -- [<content directory>]
//! [--size=<width>x<height>] [--night] [--sun=<heading>,<elevation>] [--steps=<count>]
//! [--measure]`:
//! the sun's heading and elevation in degrees (135 and 30 by default: from the right of the view, shadows falling
//! to the left), the steps as [`ShadowQuality`] has them (the High preset's by default).

mod bench;
#[path = "../test_content/content.rs"]
mod content;
#[path = "../test_content/frame_samples.rs"]
mod frame_samples;
mod measure;
mod pan;
#[path = "../test_content/patrol.rs"]
mod patrol;
#[path = "../test_content/props.rs"]
mod props;
#[path = "../test_content/series.rs"]
mod series;
#[path = "../test_content/shadows.rs"]
mod shadows;
mod sky;

use std::error::Error;

use fresnel_app::{App, AppSettings};
use fresnel_assets::{Assets, PackedSprite, ProjectSettings};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{Camera, ClearColor, Color, RenderQuality, ShadowQuality};

use crate::sky::{Mood, SunPlace};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;
/// The content directory when the command line does not give one: the test scene's.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/test_scene/content"
);
/// The zoom: meters of the world the window's height shows. The bench, close enough to see the shadows' edges.
const VIEW_HEIGHT_M: f32 = 9.0;
/// Background: almost black, linear.
const BACKGROUND: Color = Color::new(0.008, 0.008, 0.012);
/// Where the sun stands without `--sun`: from the right of the view, shadows falling to the left.
const DEFAULT_SUN: SunPlace = SunPlace {
    heading_deg: 135.0,
    elevation_deg: 30.0,
};

/// The command line's flags.
const SIZE_FLAG: &str = "--size=";
const NIGHT_FLAG: &str = "--night";
const SUN_FLAG: &str = "--sun=";
const STEPS_FLAG: &str = "--steps=";
const MEASURE_FLAG: &str = "--measure";

/// What the command line asks for.
struct Options {
    /// The window's size, logical pixels.
    size: (u32, u32),
    mood: Mood,
    sun: SunPlace,
    quality: RenderQuality,
    is_measuring: bool,
}

impl Options {
    fn from_args() -> Result<Self, Box<dyn Error>> {
        let mut options = Self {
            size: (
                WindowSettings::DEFAULT_WIDTH,
                WindowSettings::DEFAULT_HEIGHT,
            ),
            mood: Mood::default(),
            sun: DEFAULT_SUN,
            quality: RenderQuality::default(),
            is_measuring: false,
        };
        for arg in std::env::args().skip(1) {
            if let Some(size) = arg.strip_prefix(SIZE_FLAG) {
                let (width, height) = size.split_once('x').ok_or("--size=<width>x<height>")?;
                options.size = (width.parse()?, height.parse()?);
            } else if arg == NIGHT_FLAG {
                options.mood = Mood::Night;
            } else if let Some(sun) = arg.strip_prefix(SUN_FLAG) {
                let (heading, elevation) =
                    sun.split_once(',').ok_or("--sun=<heading>,<elevation>")?;
                options.sun = SunPlace {
                    heading_deg: heading.parse()?,
                    elevation_deg: elevation.parse()?,
                };
            } else if let Some(steps) = arg.strip_prefix(STEPS_FLAG) {
                let shadows = options
                    .quality
                    .shadows
                    .get_or_insert_with(ShadowQuality::default);
                shadows.steps = steps.parse()?;
            } else if arg == MEASURE_FLAG {
                options.is_measuring = true;
            }
        }
        Ok(options)
    }
}

fn add_systems(app: &mut App) {
    patrol::add_systems(app);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.sky", sky::control);
    schedule.add_system(world, stage, "demo.shadows", shadows::control);
    schedule.add_system(world, stage, "demo.pan", pan::pan);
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
    let content = content::mount(DEFAULT_CONTENT_DIR, "examples/shadows/main.rs")?;
    let camera = Camera {
        view_height: VIEW_HEIGHT_M,
        ..Camera::for_project(&settings)
    };
    let mut sprites = Assets::<PackedSprite>::new();
    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    bench::spawn(&mut app, &mut sprites, &content)?;
    let mut bindings = fresnel_input::Bindings::new();
    sky::bind(&mut bindings);
    shadows::bind(&mut bindings);
    pan::bind(&mut bindings);
    measure::bind(&mut bindings);
    fresnel_input::add_actions(&mut app, bindings);
    add_systems(&mut app);
    let world = app.world_mut();
    sky::spawn(world, options.mood, options.sun);
    world.insert_resource(options.quality);
    shadows::insert(world);
    world.insert_resource(if options.is_measuring {
        measure::Series::starting()
    } else {
        measure::Series::default()
    });
    world.insert_resource(content);
    world.insert_resource(sprites);
    world.insert_resource(settings);
    world.insert_resource(camera);
    world.insert_resource(ClearColor(BACKGROUND));

    info!("the shadows' bench: casters of every kind, a model walking, a brazier and a lamp");
    let (width, height) = options.size;
    fresnel_platform::run(
        &mut app,
        &jobs,
        WindowSettings {
            width,
            height,
            ..WindowSettings::new("Fresnel shadows demo")
        },
    )?;
    Ok(())
}
