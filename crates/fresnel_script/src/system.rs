//! Scripts added to an app: loaded and run at each tick of its simulation, or each frame of its presentation.

use fresnel_app::{App, Position, RngStream};
use fresnel_assets::{Assets, SceneRegistry, VirtualFileSystem, VirtualPath, update_assets};
use fresnel_ecs::World;
use fresnel_jobs::JobSystem;

use crate::event::ScriptEvents;
use crate::registry::register_component;
use crate::side::{Presentation, PresentationScript, Script, Side, Simulation};
use crate::tags::Tags;
use crate::{Error, ScriptFile, Scripts};

/// Name of the simulation stage loading and reloading the script files, and of its system.
const SCRIPT_FILES: &str = "script.files";

/// Runs the script at `path` of the app's `VirtualFileSystem` as a game script of the simulation, at each tick,
/// from the tick its file and the modules it requires are loaded; adding it again changes nothing.
///
/// The first call adds the simulation's scripting to the app ([`add_scripting`]). Call it before adding the
/// game's own simulation stages, which then see what the scripts did in the tick, and after the engine's that
/// report events to scripts (`fresnel_physics::add_balls`), whose events the scripts then handle in the tick.
///
/// # Errors
///
/// [`Error`] if scripting cannot be set up: the app then runs no script.
pub fn add_script(app: &mut App, path: &VirtualPath) -> Result<(), Error> {
    add_side_script::<Simulation>(app, path)
}

/// Runs the script at `path` as a game script of the presentation, once per frame after its ticks; adding it again
/// changes nothing. The first call adds the presentation's scripting to the app ([`add_scripting`]).
///
/// # Errors
///
/// [`Error`] if scripting cannot be set up: the app then runs no presentation script.
pub fn add_presentation_script(app: &mut App, path: &VirtualPath) -> Result<(), Error> {
    add_side_script::<Presentation>(app, path)
}

/// Adds scripting on side `S` to `app`, if it lacks it: the [`Scripts<S>`] resource and its [`ScriptEvents<S>`],
/// the stage running the scripts (an exclusive system: scripts reach any component), and what both sides share:
/// the stage loading and reloading script files ([`Assets<ScriptFile>`]) at each tick, so that a headless server
/// loads them too, and the engine's components scripts see (`Position`, `Tags`, `Script`,
/// `PresentationScript`), registered in the [`ScriptApi`](crate::ScriptApi) and in the scenes' registry.
///
/// Entities attaching a script ([`Script`] or [`PresentationScript`] components) run it from then on.
///
/// # Errors
///
/// [`Error`] if scripting cannot be set up: the app then runs no script on that side.
pub fn add_scripting<S: Side>(app: &mut App) -> Result<(), Error> {
    if app.world().resource::<Scripts<S>>().is_some() {
        return Ok(());
    }
    if app.world().resource::<Assets<ScriptFile>>().is_none() {
        add_shared(app);
    }
    let seed = first_draw::<S>(app);
    let world = app.world_mut();
    world.insert_resource(Scripts::<S>::new(seed)?);
    world.insert_resource(ScriptEvents::<S>::default());
    let (schedule, _) = S::schedule(app);
    let stage = schedule.add_stage(S::STAGE);
    schedule.add_exclusive_system(stage, S::STAGE, run_scripts::<S>);
    Ok(())
}

/// The first number of side `S`'s random stream, added to `app`: the seed of its scripts' `math.random`.
fn first_draw<S: Side>(app: &mut App) -> u64 {
    app.add_rng_stream::<S::Random>();
    app.world_mut()
        .resource_mut::<RngStream<S::Random>>()
        .expect("the stream was just added")
        .next_u64()
}

/// Adds scripting on side `S` if needed, then the game script at `path`.
fn add_side_script<S: Side>(app: &mut App, path: &VirtualPath) -> Result<(), Error> {
    add_scripting::<S>(app)?;
    app.world_mut()
        .resource_mut::<Scripts<S>>()
        .expect("scripting was just added")
        .add(path)
}

/// Adds what both sides share: the script files, loaded at each tick, and the engine's components.
fn add_shared(app: &mut App) {
    let world = app.world_mut();
    if world.resource::<VirtualFileSystem>().is_none() {
        world.insert_resource(VirtualFileSystem::new());
    }
    world.insert_resource(Assets::<ScriptFile>::new());
    register_component::<Position>(world);
    register_component::<Tags>(world);
    register_component::<Script>(world);
    register_component::<PresentationScript>(world);
    if world.resource::<SceneRegistry>().is_none() {
        world.insert_resource(SceneRegistry::new());
    }
    world
        .resource_mut::<SceneRegistry>()
        .expect("inserted above")
        .register::<Tags>()
        .register::<Script>()
        .register::<PresentationScript>();
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage(SCRIPT_FILES);
    schedule.add_system(world, stage, SCRIPT_FILES, update_assets::<ScriptFile>);
}

/// Runs side `S`'s scripts once.
fn run_scripts<S: Side>(world: &mut World, _: &JobSystem) {
    if let Some(mut scripts) = world.remove_resource::<Scripts<S>>() {
        scripts.run(world);
        world.insert_resource(scripts);
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;
    use std::thread;
    use std::time::{Duration, Instant};

    use fresnel_app::AppSettings;
    use fresnel_jobs::JobSystem;

    use super::*;
    use crate::ScriptStatus;
    use crate::test_support::{Content, SEED, path};

    /// How long a test waits for its scripts to load, at most.
    const LOAD_TIMEOUT: Duration = Duration::from_secs(10);
    /// Workers of the tests' job system: loads run in the background, beside the ticks.
    const WORKERS: NonZeroUsize = NonZeroUsize::new(2).expect("two is not zero");

    /// A counter: `start` runs once, `tick` counts ticks by `step`.
    fn counter(step: u32) -> String {
        format!(
            "local counter = {{}}\nfunction counter.start(state)\n    state.starts = (state.starts or 0) + 1\n    state.ticks = 0\nend\nfunction counter.tick(state)\n    state.ticks += {step}\nend\nreturn counter"
        )
    }

    /// A script whose `tick` fails.
    const BROKEN: &str =
        "local broken = {}\nfunction broken.tick(state)\n    error(\"broken\")\nend\nreturn broken";

    /// An app running scripts from test content.
    struct Game {
        app: App,
        jobs: JobSystem,
        /// Where hot reload tests change files.
        #[cfg(feature = "dev")]
        content: Content,
    }

    impl Game {
        /// A game whose content holds `files`, each a path and its source, running the scripts at `scripts`.
        fn new(test: &str, files: &[(&str, &str)], scripts: &[&str]) -> Self {
            let content = Content::new(test);
            for (file, source) in files {
                content.file(file, source);
            }
            let mut app = App::new(AppSettings::new(SEED));
            app.world_mut().insert_resource(content.mount());
            for script in scripts {
                add_script(&mut app, &path(script)).expect("scripting can be set up");
            }
            let jobs = JobSystem::with_worker_count(WORKERS).expect("the OS creates the workers");
            Self {
                app,
                jobs,
                #[cfg(feature = "dev")]
                content,
            }
        }

        fn scripts(&self) -> &Scripts<Simulation> {
            self.app.world().resource().expect("scripting was added")
        }

        fn status(&self, script: &str) -> ScriptStatus {
            self.scripts()
                .status(&path(script))
                .expect("the game runs the script")
        }

        /// The number `key` of the state of `script`.
        fn number(&self, script: &str, key: &str) -> u32 {
            let state = self
                .scripts()
                .state(&path(script))
                .expect("the game runs the script");
            state.get(key).expect("the state holds the number")
        }

        fn tick(&mut self) {
            self.app
                .run_ticks(1, &self.jobs)
                .expect("the app holds its resources");
        }

        /// Ticks until `is_done` holds, as loads finish in the background.
        fn tick_until(&mut self, is_done: impl Fn(&Self) -> bool) {
            let started = Instant::now();
            while !is_done(self) {
                assert!(started.elapsed() < LOAD_TIMEOUT, "the scripts load in time");
                self.tick();
                thread::yield_now();
            }
        }

        /// Ticks until no script file is loading.
        fn tick_until_loaded(&mut self) {
            self.tick_until(|game| {
                game.app
                    .world()
                    .resource::<Assets<ScriptFile>>()
                    .is_some_and(|assets| assets.pending() == 0)
            });
        }

        fn tick_until_status(&mut self, script: &str, status: ScriptStatus) {
            self.tick_until(|game| game.status(script) == status);
        }
    }

    #[test]
    fn start_runs_once_then_tick_at_every_tick() {
        let script = "scripts/counter.luau";
        let mut game = Game::new("start_then_tick", &[(script, &counter(1))], &[script]);
        game.tick_until_status(script, ScriptStatus::Running);
        let ticks = game.number(script, "ticks");
        for _ in 0..3 {
            game.tick();
        }
        assert_eq!(game.number(script, "ticks"), ticks + 3);
        assert_eq!(game.number(script, "starts"), 1);
    }

    #[test]
    fn a_script_starts_once_its_modules_are_loaded() {
        let script = "scripts/hole.luau";
        let mut game = Game::new(
            "modules_loaded",
            &[
                (
                    script,
                    "local par = require(\"./par\")\nreturn { start = function(state) state.par = par end }",
                ),
                ("scripts/par.luau", "return 3"),
            ],
            &[script],
        );
        game.tick_until_status(script, ScriptStatus::Running);
        assert_eq!(game.number(script, "par"), 3);
    }

    #[test]
    fn an_error_stops_its_script_only() {
        let (counter_path, broken_path) = ("scripts/counter.luau", "scripts/broken.luau");
        let mut game = Game::new(
            "error_stops",
            &[(counter_path, &counter(1)), (broken_path, BROKEN)],
            &[broken_path, counter_path],
        );
        game.tick_until_status(broken_path, ScriptStatus::Stopped);
        game.tick_until_status(counter_path, ScriptStatus::Running);
        let ticks = game.number(counter_path, "ticks");
        game.tick();
        assert_eq!(game.number(counter_path, "ticks"), ticks + 1);
        assert_eq!(game.status(broken_path), ScriptStatus::Stopped);
    }

    #[test]
    fn a_missing_module_stops_its_script() {
        let script = "scripts/lost.luau";
        let mut game = Game::new(
            "missing_module",
            &[(script, "require(\"./missing\")\nreturn {}")],
            &[script],
        );
        game.tick_until_status(script, ScriptStatus::Stopped);
    }

    #[test]
    fn a_script_that_does_not_compile_waits_for_a_fix() {
        let script = "scripts/typo.luau";
        let mut game = Game::new("does_not_compile", &[(script, "local = 1")], &[script]);
        game.tick_until_loaded();
        game.tick();
        assert_eq!(game.status(script), ScriptStatus::Loading);
    }

    #[cfg(feature = "dev")]
    mod hot_reload {
        use super::*;

        impl Game {
            /// Writes `source` to the file at `file`, then scans the content again, as hot reload does.
            fn change(&mut self, file: &str, source: &str) {
                let physical = self.content.file(file, source);
                self.app
                    .world_mut()
                    .resource_mut::<VirtualFileSystem>()
                    .expect("the game has content")
                    .refresh(&[physical])
                    .expect("test content can be scanned again");
            }
        }

        #[test]
        fn a_changed_script_keeps_its_state_and_runs_its_new_code() {
            let script = "scripts/counter.luau";
            let mut game = Game::new("reload_keeps_state", &[(script, &counter(1))], &[script]);
            game.tick_until_status(script, ScriptStatus::Running);
            let ticks = game.number(script, "ticks");
            game.change(script, &counter(100));
            game.tick_until(|game| game.number(script, "ticks") >= ticks + 100);
            assert_eq!(game.number(script, "starts"), 1, "start does not run again");
        }

        #[test]
        fn a_script_failing_to_reload_keeps_its_previous_version() {
            let script = "scripts/counter.luau";
            let mut game = Game::new("reload_fails", &[(script, &counter(1))], &[script]);
            game.tick_until_status(script, ScriptStatus::Running);
            game.change(script, "local = 1");
            game.tick_until_loaded();
            let ticks = game.number(script, "ticks");
            game.tick();
            assert_eq!(
                game.number(script, "ticks"),
                ticks + 1,
                "still counting by one"
            );
        }

        #[test]
        fn a_stopped_script_runs_again_once_fixed() {
            let script = "scripts/broken.luau";
            let mut game = Game::new("stopped_then_fixed", &[(script, BROKEN)], &[script]);
            game.tick_until_status(script, ScriptStatus::Stopped);
            // Its state was started by the broken version: `start` does not run again.
            game.change(
                script,
                "return { tick = function(state) state.fixed = 1 end }",
            );
            game.tick_until(|game| game.status(script) == ScriptStatus::Running);
            assert_eq!(game.number(script, "fixed"), 1);
        }

        #[test]
        fn a_changed_module_reloads_the_scripts_requiring_it() {
            let (script, module) = ("scripts/hole.luau", "scripts/par.luau");
            let mut game = Game::new(
                "module_changed",
                &[
                    (
                        script,
                        "local par = require(\"./par\")\nreturn { tick = function(state) state.par = par end }",
                    ),
                    (module, "return 3"),
                ],
                &[script],
            );
            game.tick_until(|game| {
                game.status(script) == ScriptStatus::Running && game.number(script, "par") == 3
            });
            game.change(module, "return 4");
            game.tick_until(|game| game.number(script, "par") == 4);
        }
    }
}
