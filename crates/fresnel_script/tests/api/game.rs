//! A headless game running scripts from test content, and the components the tests expose to them.

use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use fresnel_app::{App, AppSettings};
use fresnel_assets::{Handle, VirtualFileSystem, VirtualPath};
use fresnel_ecs::{Component, Entity, QueryState, World};
use fresnel_jobs::JobSystem;
use fresnel_script::{
    ComponentDescription, Presentation, ScriptComponent, ScriptFile, ScriptStatus, Scripts, Side,
    Simulation, Tags, register_component,
};

/// Seed of the tests' apps.
pub const SEED: u64 = 7;
/// How long a test waits for its scripts to load, at most.
pub const LOAD_TIMEOUT: Duration = Duration::from_secs(10);
/// Workers of the tests' job system: loads run in the background, beside the ticks.
const WORKERS: NonZeroUsize = NonZeroUsize::new(2).expect("two is not zero");
/// A frame's duration: one tick at the app's 60 Hz.
const FRAME: Duration = Duration::from_nanos(16_666_667);

/// A number scripts read and write, a value component: `Counter[entity] += 1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Counter(pub f32);

impl Component for Counter {}

impl ScriptComponent for Counter {
    const NAME: &'static str = "Counter";

    fn describe(description: &mut ComponentDescription<Self>) {
        description.value(
            |counter| counter.0,
            |counter, value| counter.0 = value,
            Counter,
        );
    }
}

/// A component with fields: two written, one of them unset unless given, one read only, a method.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Probe {
    pub value: f32,
    pub label: String,
    pub limit: Option<f32>,
    pub total: f32,
}

impl Component for Probe {}

impl ScriptComponent for Probe {
    const NAME: &'static str = "Probe";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field(
                "value",
                |probe| probe.value,
                |probe, value| probe.value = value,
            )
            .field(
                "label",
                |probe| probe.label.clone(),
                |probe, label| probe.label = label,
            )
            .field_or_nil(
                "limit",
                |probe| probe.limit,
                |probe, limit| probe.limit = limit,
            )
            .read_only("total", |probe| probe.total)
            .method("add", |probe, amount: f32| probe.total += amount)
            .constructed_by(Probe::default);
    }
}

/// A mark of one of two shapes, a component with a field only one shape has: a dot, or a ring with its radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    Dot,
    Ring { radius: f32 },
}

impl Component for Mark {}

impl ScriptComponent for Mark {
    const NAME: &'static str = "Mark";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field(
                "shape",
                |mark| match mark {
                    Mark::Dot => "dot".to_owned(),
                    Mark::Ring { .. } => "ring".to_owned(),
                },
                |mark, shape: String| {
                    *mark = if shape == "ring" {
                        Mark::Ring { radius: 1.0 }
                    } else {
                        Mark::Dot
                    };
                },
            )
            .optional_field(
                "radius",
                |mark| match *mark {
                    Mark::Dot => None,
                    Mark::Ring { radius } => Some(radius),
                },
                |mark, new_radius| match mark {
                    Mark::Dot => Err("a dot has no radius".to_owned()),
                    Mark::Ring { radius } => {
                        *radius = new_radius;
                        Ok(())
                    }
                },
            )
            .constructed_by(|| Mark::Dot);
    }
}

/// A layer, a whole number: a value component.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer(pub i32);

impl Component for Layer {}

impl ScriptComponent for Layer {
    const NAME: &'static str = "Layer";

    fn describe(description: &mut ComponentDescription<Self>) {
        description.value(|layer| layer.0, |layer, value| layer.0 = value, Layer);
    }
}

/// A component naming an asset by its path: a script file, the one asset the scripts' crate has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Badge(pub Handle<ScriptFile>);

impl Component for Badge {}

impl ScriptComponent for Badge {
    const NAME: &'static str = "Badge";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .asset_field("script", |badge| badge.0, |badge, script| badge.0 = script)
            .constructed_by(|| Badge(Handle::from_index(u32::MAX)));
    }
}

/// An app running scripts from test content, ticked by the tests.
pub struct Game {
    pub app: App,
    jobs: JobSystem,
    root: PathBuf,
}

impl Game {
    /// A game whose content holds `files`, each a path and its source, with the tests' components exposed.
    pub fn new(test: &str, files: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join("fresnel_script_api").join(test);
        if root.exists() {
            fs::remove_dir_all(&root).expect("the previous run's content can be removed");
        }
        let mut game = Self {
            app: App::new(AppSettings::new(SEED)),
            jobs: JobSystem::with_worker_count(WORKERS).expect("the OS creates the workers"),
            root,
        };
        for (file, source) in files {
            game.write(file, source);
        }
        let mut content = VirtualFileSystem::new();
        content
            .mount_directory("tests", &game.root)
            .expect("test content can be mounted");
        let world = game.app.world_mut();
        world.insert_resource(content);
        register_component::<Counter>(world);
        register_component::<Probe>(world);
        register_component::<Mark>(world);
        register_component::<Layer>(world);
        register_component::<Badge>(world);
        game
    }

    /// Writes `source` to the content's file at `file`; returns its path on disk.
    pub fn write(&self, file: &str, source: &str) -> PathBuf {
        let physical = self.root.join(file);
        fs::create_dir_all(physical.parent().expect("a file lies in a directory"))
            .expect("the file's directories can be created");
        fs::write(&physical, source).expect("the file can be written");
        physical
    }

    /// Runs the content's script at `path` as a game script of the simulation.
    pub fn add_script(&mut self, script: &str) {
        fresnel_script::add_script(&mut self.app, &path(script)).expect("scripting can be set up");
    }

    /// Runs the content's script at `path` as a game script of the presentation.
    pub fn add_presentation_script(&mut self, script: &str) {
        fresnel_script::add_presentation_script(&mut self.app, &path(script))
            .expect("scripting can be set up");
    }

    pub fn world(&mut self) -> &mut World {
        self.app.world_mut()
    }

    /// Where the script at `script` of side `S` stands.
    pub fn status<S: Side>(&self, script: &str) -> Option<ScriptStatus> {
        self.app
            .world()
            .resource::<Scripts<S>>()
            .and_then(|scripts| scripts.status(&path(script)))
    }

    /// Runs one tick, simulation only.
    pub fn tick(&mut self) {
        self.app
            .run_ticks(1, &self.jobs)
            .expect("the app holds its resources");
    }

    /// Runs one frame: its tick, then the presentation.
    pub fn frame(&mut self) {
        self.app
            .frame(FRAME, &self.jobs)
            .expect("the app holds its resources");
    }

    /// Runs `step` until `is_done` holds, as loads finish in the background.
    pub fn run_until(&mut self, step: fn(&mut Self), is_done: impl Fn(&Self) -> bool) {
        let started = Instant::now();
        while !is_done(self) {
            assert!(started.elapsed() < LOAD_TIMEOUT, "the scripts load in time");
            step(self);
            thread::yield_now();
        }
    }

    /// Ticks until the simulation's script at `script` stands at `status`.
    pub fn tick_until(&mut self, script: &str, status: ScriptStatus) {
        let started = Instant::now();
        while self.status::<Simulation>(script) != Some(status) {
            assert!(
                started.elapsed() < LOAD_TIMEOUT,
                "`{script}` reaches {status:?} in time: it stays {:?}",
                self.status::<Simulation>(script)
            );
            self.tick();
            thread::yield_now();
        }
    }

    /// Runs frames until the presentation's script at `script` runs.
    pub fn frame_until_running(&mut self, script: &str) {
        self.run_until(Self::frame, |game| {
            game.status::<Presentation>(script) == Some(ScriptStatus::Running)
        });
    }

    /// Every entity whose tags hold `tag`, sorted.
    pub fn tagged(&mut self, tag: &str) -> Vec<Entity> {
        let world = self.world();
        let mut entities: Vec<Entity> = QueryState::<(Entity, &Tags)>::new(world)
            .iter(world)
            .filter(|(_, tags)| tags.0.iter().any(|held| held == tag))
            .map(|(entity, _)| entity)
            .collect();
        entities.sort_unstable();
        entities
    }

    /// The counter of `entity`.
    pub fn counter(&self, entity: Entity) -> f32 {
        self.app
            .world()
            .get::<Counter>(entity)
            .expect("the entity has a counter")
            .0
    }
}

pub fn path(text: &str) -> VirtualPath {
    VirtualPath::new(text).expect("test paths are valid")
}
