//! Showcase demo: the first "stylish" render of the engine and its quality presets
//! (docs/architecture/rendering.md#quality-presets). The test model walks through a long, dark nave built from the
//! test scene's props (stone pillars, braziers whose fires flicker, barrels, polished metal balls), firing glowing
//! orbs that light what they pass; the camera follows it.
//!
//! Render and pack the test scene's props, the orb and the test model first, as `examples/test_scene/main.rs`
//! explains, plus the orb:
//!
//! ```text
//! cargo run -p fresnel_tools -- render target/test_scene/orb.blend --output target/test_scene/orb --project crates/fresnel_platform/examples/test_content/project.ron
//! cargo run -p fresnel_tools -- pack target/test_scene/orb --output target/test_scene/content/sprites/orb --project crates/fresnel_platform/examples/test_content/project.ron
//! ```
//!
//! Then run `cargo run -p fresnel_platform --example showcase --release --features dev,profiling [-- <content
//! directory>] [--size=<width>x<height>] [--measure] [--decals] [--wet] [--fog] [--lights] [--graded]`: the content
//! is read from `target/test_scene/content` unless another directory is given; `--measure` measures every preset at
//! once;
//! `--decals` lays 256 scorch marks over the nave's floor (the test scene's `scorch`, packed as
//! `examples/decals/main.rs` explains), to measure the decals' cost (docs/performance.md); `--fog` lays mist on the
//! nave's floor, the fires lighting it; `--lights` hangs a lamp, a spot light, over each metal ball and sets four
//! panels of cold light, area lights, high on the walls, all casting shadows; `--graded` gives the middle of the nave
//! its own grading, every effect on. All four together measure M8's additions at once. `--wet` covers the floor with
//! puddles (the test scene's `puddle`, packed as the scorch mark): the fires, the orbs and the pillars show in them,
//! and nearly every pixel of the floor asks for a reflection, the most the screen-space reflections can cost.
//!
//! | Key | Does |
//! |---|---|
//! | W A S D (Z Q S D), arrows, left stick | Walks |
//! | Space, gamepad South or right trigger | Fires an orb where the model faces |
//! | Left mouse button | Fires an orb towards the cursor |
//! | 1 to 4 | Quality preset: Low, Medium, High, Ultra |
//! | X, B, L | The anti-aliasing, the bloom, the lights' limits: one effect changed makes a custom profile |
//! | H, K, O, J | The shadows: off or on, the next steps, the next count of lights casting shadows at one place (1 to 4), the other resolution |
//! | U | Opens or closes the roof: a bright moon, or the faint one |
//! | T | The other tonemapper (AgX, ACES filmic) |
//! | V | VSync on or off |
//! | M | Measures every preset, over a lap of the autopilot's round each (about a minute and a half), and logs the figures; the autopilot walks and fires meanwhile. M again stops it |
//! | F3 | The profiling overlay, which shows the quality in use |
//! | F4 | The debug views: the light alone, the shadows, the lights per tile, each layer of the G-buffer, the bloom, the motion |
//!
//! The fires must flicker, their light with their flames; the orbs must glow white at their heart and blue at
//! their rim, a soft glow around them, and light the floor, the pillars and the metal they pass in cold blue
//! against the fires' orange; polished metal must catch every light. Each preset and each effect must switch at
//! once, without a pause or a black frame. The figures recorded are in `docs/performance.md`.
//!
//! The fires' light must stop at the pillars, the walker's shadow must follow its steps, a brazier's ring of shadow
//! must stay whole while the walker stands in front of it, and the shadows must hold
//! still, without grain or flicker, while the camera follows. F4's shadows view tints each light's shadows with its
//! channel's color and circles the lights casting them: as many as the preset allows (O changes it), the brightest
//! where the camera looks; a fire giving its channel up to another fades its shadows out, never at once. The moon
//! takes a channel from the fires only through the open roof (U).

#[path = "../test_content/content.rs"]
mod content;
#[path = "../test_content/frame_samples.rs"]
mod frame_samples;
mod measure;
mod nave;
mod orbs;
mod player;
#[path = "../test_content/props.rs"]
mod props;
#[path = "../test_content/scorch.rs"]
mod scorch;
#[path = "../test_content/series.rs"]
mod series;
mod settings;
#[path = "../test_content/shadows.rs"]
mod shadows;

use std::error::Error;

use fresnel_app::{App, AppSettings};
use fresnel_assets::{Assets, PackedSprite, ProjectSettings, VirtualPath};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_jobs::JobSystem;
use fresnel_platform::WindowSettings;
use fresnel_render::{Bloom, Camera, ClearColor, RenderQuality, Tonemapping};

use crate::measure::Series;
use crate::orbs::OrbSprite;
use crate::player::PlayerCommand;
use crate::props::{Prop, Props};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;
/// The content directory when the command line does not give one: the test scene's.
const DEFAULT_CONTENT_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/test_scene/content"
);
/// The test model's description, in the content.
const MODEL: &str = "sprites/test_model/sprite.ron";
/// The zoom: meters of the world the window's height shows. The model and a few pillars around it.
const VIEW_HEIGHT_M: f32 = 9.0;
/// The command line's flags.
const SIZE_FLAG: &str = "--size=";
const MEASURE_FLAG: &str = "--measure";

/// What the command line adds to the nave, each by its flag.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Addition {
    /// `--decals`: its floor covered with scorch marks.
    Decals,
    /// `--wet`: its floor under puddles.
    Wet,
    /// `--fog`: mist on its floor.
    Fog,
    /// `--lights`: lamps over the metal balls and panels of light on the walls.
    Lights,
    /// `--graded`: a place of it with its own grading.
    Graded,
}

impl Addition {
    /// Each addition by its flag.
    const FLAGS: [(&'static str, Self); 5] = [
        ("--decals", Self::Decals),
        ("--wet", Self::Wet),
        ("--fog", Self::Fog),
        ("--lights", Self::Lights),
        ("--graded", Self::Graded),
    ];
}

/// What the command line asks for.
struct Options {
    /// The window's size, logical pixels.
    size: (u32, u32),
    is_measuring: bool,
    /// What it adds to the nave.
    additions: Vec<Addition>,
}

impl Options {
    fn from_args() -> Result<Self, Box<dyn Error>> {
        let mut options = Self {
            size: (
                WindowSettings::DEFAULT_WIDTH,
                WindowSettings::DEFAULT_HEIGHT,
            ),
            is_measuring: false,
            additions: Vec::new(),
        };
        for arg in std::env::args().skip(1) {
            if let Some(size) = arg.strip_prefix(SIZE_FLAG) {
                let (width, height) = size.split_once('x').ok_or("--size=<width>x<height>")?;
                options.size = (width.parse()?, height.parse()?);
            } else if arg == MEASURE_FLAG {
                options.is_measuring = true;
            } else if let Some(&(_, addition)) =
                Addition::FLAGS.iter().find(|(flag, _)| arg == *flag)
            {
                options.additions.push(addition);
            }
        }
        Ok(options)
    }

    /// Whether the command line adds `addition` to the nave.
    fn adds(&self, addition: Addition) -> bool {
        self.additions.contains(&addition)
    }
}

fn add_systems(app: &mut App) {
    let (schedule, world) = app.input_mut();
    let stage = schedule.add_stage("demo.input");
    schedule.add_system(world, stage, "demo.send_commands", player::send_commands);

    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.simulation");
    schedule.add_system(world, stage, "demo.walk", player::walk);
    schedule.add_system(world, stage, "demo.launch_orbs", orbs::launch);
    schedule.add_system(world, stage, "demo.fly_orbs", orbs::fly);

    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.settings", settings::control);
    schedule.add_system(world, stage, "demo.shadows", shadows::control);
    schedule.add_system(world, stage, "demo.switch_moon", nave::switch_moon);
    schedule.add_system(world, stage, "demo.measure", measure::measure);
    schedule.add_system(world, stage, "demo.show_walker", player::show_walker);
    schedule.add_system(world, stage, "demo.follow_walker", player::follow_walker);
    schedule.add_system(world, stage, "demo.flicker", nave::flicker_fires);
}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let options = Options::from_args()?;
    let settings = ProjectSettings::load(content::PROJECT_FILE)?;
    let content = content::mount(DEFAULT_CONTENT_DIR, "examples/showcase/main.rs")?;
    let mut sprites = Assets::<PackedSprite>::new();
    let props = Props::load(&mut sprites, &content)?;
    let model = sprites.load(&content, &VirtualPath::new(MODEL)?);
    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    app.add_input_stream::<PlayerCommand>();
    let mut bindings = fresnel_input::Bindings::new();
    player::bind(&mut bindings);
    settings::bind(&mut bindings);
    shadows::bind(&mut bindings);
    nave::bind(&mut bindings);
    measure::bind(&mut bindings);
    fresnel_input::add_actions(&mut app, bindings);
    add_systems(&mut app);

    let world = app.world_mut();
    nave::spawn(world, &props);
    if options.adds(Addition::Decals) {
        nave::scorch(world, scorch::load(&mut sprites, &content)?);
    }
    if options.adds(Addition::Wet) {
        nave::wet(
            world,
            sprites.load(&content, &VirtualPath::new(nave::PUDDLE)?),
        );
    }
    if options.adds(Addition::Fog) {
        nave::lay_mist(world);
    }
    if options.adds(Addition::Lights) {
        nave::light_up(world);
    }
    if options.adds(Addition::Graded) {
        nave::grade(world);
    }
    player::spawn(world, model, false);
    world.insert_resource(OrbSprite::new(props.still(Prop::Orb, 0.0)));
    world.insert_resource(Camera {
        view_height: VIEW_HEIGHT_M,
        target: nave::entrance(),
        ..Camera::for_project(&settings)
    });
    world.insert_resource(ClearColor(nave::BACKGROUND));
    let quality = RenderQuality::default();
    world.insert_resource(quality);
    shadows::insert(world);
    world.insert_resource(Tonemapping::default());
    world.insert_resource(Bloom::default());
    let mut series = Series::default();
    if options.is_measuring {
        series.start();
    }
    world.insert_resource(series);
    world.insert_resource(content);
    world.insert_resource(sprites);
    world.insert_resource(settings);

    info!(
        "the showcase: quality {quality}; 1 to 4 for the presets, X B L for one effect, T for the tonemapper, U for \
         the roof, M to measure"
    );
    let window = WindowSettings {
        width: options.size.0,
        height: options.size.1,
        ..WindowSettings::new("Fresnel showcase")
    };
    fresnel_platform::run(&mut app, &jobs, window)?;
    Ok(())
}
