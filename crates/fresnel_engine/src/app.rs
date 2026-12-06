//! The application of a game: its settings, its setup, its systems, and the game loop that runs
//! them in a window.

use std::error::Error;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use fresnel_anim::AnimationLoader;
use fresnel_assets::{AssetConfig, Assets};
use fresnel_audio::{Audio, AudioConfig, SoundLoader, StreamedSoundLoader};
use fresnel_debug::DebugDraw;
use fresnel_ecs::{Component, IntoSystem, Resource, Schedule, TypeRegistry, World};
use fresnel_input::Input;
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::IsoProjection;
use fresnel_physics::{Physics, PhysicsConfig, move_bodies, update_sensors};
use fresnel_platform::{Platform, WindowConfig};
use fresnel_render::{RenderConfig, RenderError, Renderer};
use fresnel_scene::{SceneLoader, Scenes};
use fresnel_spatial::{SpatialConfig, SpatialIndex, index_positions};

use crate::animation::animate_sprites;
use crate::game_loop::{Flow, GameLoop};
use crate::interpolation::{interpolate_lights, interpolate_sprites};
use crate::scenes::{engine_scene_types, update_scenes};
use crate::shapes::draw_physics_shapes;
use crate::sound::update_audio;

/// The size of the window a game opens by default, in pixels.
pub const DEFAULT_WINDOW_SIZE: (u32, u32) = (1280, 720);

/// The folder of the log files and of the crash reports by default, relative to the working
/// folder.
pub const DEFAULT_LOG_FOLDER: &str = "logs";

/// The folder of the assets by default, relative to the working folder.
pub const DEFAULT_ASSET_FOLDER: &str = "assets";

/// The settings of an [`App`]: those of each module the game loop starts.
#[derive(Clone, Debug)]
pub struct AppConfig {
    /// The log file and the crash reports (see `docs/engine/procedures/log.md`).
    pub log: fresnel_log::Config,
    /// The jobs that run the systems and load the assets (see `docs/engine/procedures/jobs.md`).
    pub jobs: JobConfig,
    /// The window (see `docs/engine/procedures/platform.md`).
    pub window: WindowConfig,
    /// The renderer (see `docs/engine/procedures/render.md`).
    pub render: RenderConfig,
    /// The assets (see `docs/engine/procedures/assets.md`).
    pub assets: AssetConfig,
    /// The spatial index, and the index of the physics (see `docs/engine/procedures/spatial.md`
    /// and `docs/engine/procedures/physics.md`).
    pub spatial: SpatialConfig,
    /// The physics: its gravity (see `docs/engine/procedures/physics.md`).
    pub physics: PhysicsConfig,
    /// The audio (see `docs/engine/procedures/audio.md`).
    pub audio: AudioConfig,
}

impl AppConfig {
    /// The settings of the game `name`, of version `version`, whose art uses `projection`.
    ///
    /// The window is titled `name`, of [`DEFAULT_WINDOW_SIZE`], and resizable. The logs are
    /// written to `logs/<name>.log`, and the assets read from `assets/`, both relative to the
    /// working folder. The other settings are those of each module by default.
    #[must_use]
    pub fn new(name: &str, version: &str, projection: IsoProjection) -> Self {
        let (width, height) = DEFAULT_WINDOW_SIZE;
        Self {
            log: fresnel_log::Config::new(DEFAULT_LOG_FOLDER, name, version),
            jobs: JobConfig::default(),
            window: WindowConfig::new(name, width, height),
            render: RenderConfig::new(projection),
            assets: AssetConfig::new(PathBuf::from(DEFAULT_ASSET_FOLDER)),
            spatial: SpatialConfig::default(),
            physics: PhysicsConfig::default(),
            audio: AudioConfig::default(),
        }
    }
}

/// What a game gets to set up its world before the first frame.
pub struct Setup<'a> {
    /// The world of the game, empty but for what the setups before this one put in it.
    pub world: &'a mut World,
    /// The assets, to load the images of the sprites, the animations, the sounds and the scenes.
    /// Once the setup is done, the engine moves them into the world, where the systems find them
    /// as the [`Assets`] resource.
    pub assets: &'a mut Assets,
    /// The scenes, to spawn those of the game, which the game loop spawns into the world once
    /// their files are loaded. Once the setup is done, the engine moves them into the world, where
    /// the systems find them as the [`Scenes`] resource.
    pub scenes: &'a mut Scenes,
    /// The input, to declare the actions and bind them. The systems read them through the
    /// [`Actions`](crate::Actions) resource. In the development builds, it already holds the
    /// action that shows and hides the [`DebugDraw`].
    pub input: &'a mut Input,
    /// The audio, to create the groups of sounds and start the music. Once the setup is done,
    /// the engine moves it into the world, where the systems find it as the [`Audio`] resource.
    pub audio: &'a mut Audio,
}

/// A step of the setup of a game.
type SetupFn = Box<dyn FnOnce(&mut Setup<'_>)>;

/// A game: its settings, its setup and its systems, run by the game loop.
///
/// ```no_run
/// use fresnel_engine::prelude::*;
///
/// fn walk(mut positions: Query<&mut Position>) {
///     for position in &mut positions {
///         position.current += Vec3::X * TICK_DURATION.as_secs_f32();
///     }
/// }
///
/// let projection = IsoProjection::new(Vec2::new(128.0, 64.0), 64.0);
/// App::new(AppConfig::new("my_game", "0.1.0", projection))
///     .setup(|setup| {
///         let hero = setup.assets.load::<Image>("hero.png");
///         setup.world.spawn(Camera::new(WorldPos::ZERO));
///         setup.world.spawn((Position::new(WorldPos::ZERO), Sprite::new(hero, WorldPos::ZERO)));
///     })
///     .add_tick_system(walk)
///     .run()
///     .expect("the game should start");
/// ```
#[must_use = "an app does nothing until it runs"]
pub struct App {
    config: AppConfig,
    /// The types the scenes of the game may hold.
    scene_types: TypeRegistry,
    world: World,
    setups: Vec<SetupFn>,
    tick: Schedule,
    frame: Schedule,
}

impl App {
    /// A game with the settings `config`, an empty world and no systems.
    pub fn new(config: AppConfig) -> Self {
        let (tick, frame) = engine_schedules();
        Self {
            config,
            scene_types: engine_scene_types(),
            world: World::new(),
            setups: Vec::new(),
            tick,
            frame,
        }
    }

    /// Adds a step to the setup of the game, after those already added. The steps run in order
    /// when the game starts, before the first frame.
    pub fn setup(mut self, setup: impl FnOnce(&mut Setup<'_>) + 'static) -> Self {
        self.setups.push(Box::new(setup));
        self
    }

    /// Registers the component type `C`, which the scenes of the game hold, under the name its
    /// `SERIALISE` constant gives it (see `docs/engine/procedures/scene.md`).
    ///
    /// The components of the engine that are serialised are registered already: `position`,
    /// `include`, `collider`, `velocity`, `gravity`, `sensor`, `sprite`, `animator` and `camera`.
    ///
    /// # Panics
    ///
    /// Panics if `C` is not serialised, or if another component type is registered under the
    /// same name, such as one of the engine.
    pub fn register_component<C: Component>(mut self) -> Self {
        self.scene_types.register_component::<C>();
        self
    }

    /// Registers the resource type `R`, which the scenes of the game hold, under the name its
    /// `SERIALISE` constant gives it (see `docs/engine/procedures/scene.md`).
    ///
    /// # Panics
    ///
    /// Panics if `R` is not serialised, or if another resource type is registered under the same
    /// name.
    pub fn register_resource<R: Resource>(mut self) -> Self {
        self.scene_types.register_resource::<R>();
        self
    }

    /// The types the scenes of the game may hold, those of the engine included: to read its scene
    /// files without running it, as its tests do with
    /// [`World::read_text`](fresnel_ecs::World::read_text).
    #[must_use]
    pub fn scene_types(&self) -> &TypeRegistry {
        &self.scene_types
    }

    /// Adds a system to the tick schedule, after those already added: the simulation, run
    /// [`TICK_RATE_HZ`](fresnel_ecs::TICK_RATE_HZ) times per second.
    ///
    /// # Panics
    ///
    /// Panics if two parameters of `system` conflict (see `docs/engine/procedures/ecs.md`).
    pub fn add_tick_system<Marker>(mut self, system: impl IntoSystem<Marker>) -> Self {
        self.tick.add_system(system);
        self
    }

    /// Adds a system to the frame schedule, after those already added: the presentation, run
    /// once per frame.
    ///
    /// # Panics
    ///
    /// Panics if two parameters of `system` conflict (see `docs/engine/procedures/ecs.md`).
    pub fn add_frame_system<Marker>(mut self, system: impl IntoSystem<Marker>) -> Self {
        self.frame.add_system(system);
        self
    }

    /// Starts the game, and runs it until its window is closed or a system asks to exit.
    ///
    /// It starts the logs, the jobs, the window, the renderer, the assets, the scenes and the
    /// audio, runs the setup, then the game loop, until the end of the game. Called once, on the
    /// main thread, which the window needs.
    ///
    /// # Errors
    ///
    /// Returns the [`AppError`] of the first module that could not start, after writing it to
    /// the log file when the logs started.
    ///
    /// # Panics
    ///
    /// Resumes the panic of a setup step or of a system, and panics if a system removed a
    /// resource of the engine.
    pub fn run(self) -> Result<(), AppError> {
        fresnel_log::init(self.config.log.clone())?;
        let result = self.play();
        if let Err(error) = &result {
            fresnel_log::error!("{error}");
        }
        // The lines of the log still buffered, which may explain an error.
        fresnel_log::flush();
        result
    }

    /// Starts the modules of the engine once the logs are started, runs the setup, then the
    /// game loop until the end of the game.
    fn play(self) -> Result<(), AppError> {
        let Self {
            config,
            scene_types,
            mut world,
            setups,
            mut tick,
            mut frame,
        } = self;
        let jobs = Arc::new(JobSystem::new(config.jobs).map_err(AppError::Jobs)?);
        let mut platform = Platform::new()?;
        let window = platform.create_window(&config.window)?;
        let mut renderer = Renderer::new(&window, config.render)?;
        let mut assets = Assets::new(Arc::clone(&jobs), config.assets).map_err(AppError::Assets)?;
        assets.register_loader(AnimationLoader);
        assets.register_loader(SoundLoader);
        assets.register_loader(StreamedSoundLoader);
        assets.register_loader(SceneLoader);
        let mut scenes = Scenes::new(scene_types);
        let mut audio = Audio::new(config.audio);
        world.insert_resource(SpatialIndex::new(config.spatial));
        world.insert_resource(Physics::new(config.spatial, config.physics));

        let mut input = Input::new();
        // Before the setup, so that it can bind the action that shows and hides it.
        let debug = DebugDraw::new(&mut input);
        world.insert_resource(debug);
        for setup in setups {
            setup(&mut Setup {
                world: &mut world,
                assets: &mut assets,
                scenes: &mut scenes,
                input: &mut input,
                audio: &mut audio,
            });
        }
        world.insert_resource(assets);
        world.insert_resource(scenes);
        world.insert_resource(audio);
        add_engine_tick_end(&mut tick);
        add_engine_frame_end(&mut frame);
        let mut game = GameLoop::new(world, input, tick, frame);

        let mut events = Vec::new();
        let mut debug_lines = Vec::new();
        let mut previous_frame = Instant::now();
        loop {
            platform.poll_events(&mut events);
            let now = Instant::now();
            let elapsed = now - previous_frame;
            previous_frame = now;
            engine_assets(game.world_mut()).update();
            // Before the frame, so that its systems see the entities of the scenes loaded since
            // the previous one.
            update_scenes(game.world_mut());
            if game.run_frame(&events, elapsed, &jobs) == Flow::Exit {
                return Ok(());
            }
            // Before the draw, so that the sounds the frame played start as soon as possible.
            update_audio(game.world_mut());
            // Copied out of the world while the renderer reads it, into memory kept from frame to
            // frame: empty in the release builds.
            let world = game.world_mut();
            debug_lines.clear();
            debug_lines.extend_from_slice(
                world
                    .resource::<DebugDraw>()
                    .expect("the systems of the game do not remove the `DebugDraw` of the engine")
                    .lines(),
            );
            // Out of the world while the renderer reads both.
            let assets = world
                .remove_resource::<Assets>()
                .expect("the systems of the game do not remove the `Assets` of the engine");
            renderer.render(world, &assets, &debug_lines);
            world.insert_resource(assets);
            fresnel_profile::mark_frame();
        }
    }
}

/// The tick and the frame schedules of a game, with the systems of the engine that run before
/// those of the game.
pub(crate) fn engine_schedules() -> (Schedule, Schedule) {
    // First, so that the systems of the game find the entities where the last schedule left
    // them.
    let mut tick = Schedule::new();
    tick.add_system(index_positions);
    let mut frame = Schedule::new();
    frame.add_system(index_positions);
    // Before the systems of the game, so that they see where the frame draws each sprite and
    // each light.
    frame
        .add_system(interpolate_sprites)
        .add_system(interpolate_lights);
    (tick, frame)
}

/// Adds the systems of the engine that run after those of the game to the tick schedule.
pub(crate) fn add_engine_tick_end(tick: &mut Schedule) {
    // After the systems of the game, so that the velocities they set move the bodies in this
    // tick, and the sensors see where the bodies end it.
    tick.add_system(move_bodies).add_system(update_sensors);
}

/// Adds the systems of the engine that run after those of the game to the frame schedule.
pub(crate) fn add_engine_frame_end(frame: &mut Schedule) {
    // After the systems of the game, so that an animation they switch to shows from this frame.
    frame.add_system(animate_sprites);
    // Left out of the release builds, where nothing is drawn.
    if fresnel_debug::ENABLED {
        frame.add_system(draw_physics_shapes);
    }
}

/// The assets the engine keeps in `world`.
fn engine_assets(world: &mut World) -> &mut Assets {
    world
        .resource_mut::<Assets>()
        .expect("the systems of the game do not remove the `Assets` of the engine")
}

/// Why an [`App`] could not start.
#[derive(Debug)]
#[non_exhaustive]
pub enum AppError {
    /// The logs could not start.
    Log(fresnel_log::InitError),
    /// The worker threads of the jobs could not start.
    Jobs(io::Error),
    /// SDL, or the window, could not start.
    Platform(fresnel_platform::Error),
    /// The renderer could not start.
    Render(RenderError),
    /// The loader thread of the assets, or the watcher of their files, could not start.
    Assets(io::Error),
}

impl fmt::Display for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Log(error) => write!(formatter, "the logs could not start: {error}"),
            Self::Jobs(error) => write!(formatter, "the jobs could not start: {error}"),
            Self::Platform(error) => write!(formatter, "the window could not open: {error}"),
            Self::Render(error) => write!(formatter, "the renderer could not start: {error}"),
            Self::Assets(error) => write!(formatter, "the assets could not start: {error}"),
        }
    }
}

impl Error for AppError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Log(error) => Some(error),
            Self::Jobs(error) | Self::Assets(error) => Some(error),
            Self::Platform(error) => Some(error),
            Self::Render(error) => Some(error),
        }
    }
}

impl From<fresnel_log::InitError> for AppError {
    fn from(error: fresnel_log::InitError) -> Self {
        Self::Log(error)
    }
}

impl From<fresnel_platform::Error> for AppError {
    fn from(error: fresnel_platform::Error) -> Self {
        Self::Platform(error)
    }
}

impl From<RenderError> for AppError {
    fn from(error: RenderError) -> Self {
        Self::Render(error)
    }
}
