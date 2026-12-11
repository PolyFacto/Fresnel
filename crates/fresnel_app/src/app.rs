//! The application: a world, its simulation at a fixed timestep, and its presentation once per frame.

use std::any;
use std::num::NonZeroU32;
use std::time::Duration;

use fresnel_core::log::Level;
use fresnel_core::{log_every, profile_count, profile_scope};
use fresnel_ecs::{Error, Schedule, World};
use fresnel_jobs::JobSystem;

use crate::input::{self, InputCommands};
use crate::phase::{Phase, PhaseHook};
use crate::position::track_positions;
use crate::rng_stream::{RngStream, RngStreamName};
use crate::simulation::Simulation;
use crate::tick_events::{self, TickEvents};
use crate::time::{FrameTime, SimulationTime, set_resource};
use crate::timestep::{FixedTimestep, FrameSteps};

/// Interval between two warnings that the simulation fell behind real time.
const FELL_BEHIND_REPORT_INTERVAL: Duration = Duration::from_secs(5);
/// Milliseconds in a second, for messages.
const MILLIS_PER_SEC: f32 = 1_000.0;
/// Name of the simulation's first stage, and of its system, which records each [`Position`](crate::Position) as
/// where its entity stood when the tick began.
const TRACK_POSITIONS: &str = "app.track_positions";

/// How an [`App`] runs: its seed and its timestep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppSettings {
    /// The seed of every random number stream of the simulation. The same seed, with the same input
    /// commands, replays the same game.
    pub seed: u64,
    /// Simulation ticks per second, whatever the display's frame rate.
    pub tick_rate_hz: NonZeroU32,
    /// Most ticks a frame runs; the ticks beyond are dropped (see [`FixedTimestep`]).
    pub max_ticks_per_frame: NonZeroU32,
}

impl AppSettings {
    /// Default tick rate: 60 Hz, the frame rate of the minimum hardware target (ADR 0011).
    pub const DEFAULT_TICK_RATE_HZ: NonZeroU32 = NonZeroU32::new(60).expect("60 is not zero");
    /// Default tick cap of a frame: 8 ticks, 133 ms of game time at 60 Hz. Beyond, the game slows down rather
    /// than spending ever longer frames catching up.
    pub const DEFAULT_MAX_TICKS_PER_FRAME: NonZeroU32 = NonZeroU32::new(8).expect("8 is not zero");

    /// Settings with `seed`, and the default tick rate and tick cap.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            tick_rate_hz: Self::DEFAULT_TICK_RATE_HZ,
            max_ticks_per_frame: Self::DEFAULT_MAX_TICKS_PER_FRAME,
        }
    }
}

/// The application skeleton: a [`World`], a **simulation** schedule run at a fixed timestep, an **input**
/// schedule run before each tick of a frame, and a **presentation** schedule run once per frame (ADR 0011,
/// ADR 0012).
///
/// - The simulation holds the game state. Its systems read [`SimulationTime`], draw from seeded
///   [`RngStream`]s and consume [`InputCommands`]; never the wall clock, the window or raw input. It runs
///   alone in headless runs ([`run_ticks`](Self::run_ticks)): tests, replays, a dedicated server.
/// - The input schedule turns what the player does (actions, the cursor) into the commands of the tick about
///   to run: held buttons are seen by every tick, a press by one tick only, whatever the frame rate.
/// - The presentation (rendering, audio, effects, UI) reads the game state and [`FrameTime`] to draw between
///   two ticks. It never changes the game state.
///
/// Each [`frame`](Self::frame) runs the input schedule and a tick 0, 1 or several times, as real time requires,
/// then the presentation once: the game plays the same at 30, 60 or 240 frames per second.
pub struct App {
    world: World,
    simulation: Simulation,
    input: Schedule,
    presentation: Schedule,
    phase_hooks: Vec<PhaseHook>,
    timestep: FixedTimestep,
    seed: u64,
}

impl App {
    /// An app with an empty world and empty schedules. The world holds [`SimulationTime`] and [`FrameTime`]
    /// from the start, so that systems reading them can run in any order.
    #[must_use]
    pub fn new(settings: AppSettings) -> Self {
        let timestep = FixedTimestep::new(settings.tick_rate_hz, settings.max_ticks_per_frame);
        let mut world = World::new();
        world.insert_resource(SimulationTime::new(0, timestep.step_secs()));
        world.insert_resource(FrameTime::new(0.0, 0.0));
        let mut simulation = Simulation::new(timestep.step_secs());
        let schedule = simulation.schedule_mut();
        let stage = schedule.add_stage(TRACK_POSITIONS);
        schedule.add_system(&mut world, stage, TRACK_POSITIONS, track_positions);
        Self {
            world,
            simulation,
            input: Schedule::new(),
            presentation: Schedule::new(),
            phase_hooks: Vec::new(),
            timestep,
            seed: settings.seed,
        }
    }

    /// The world.
    #[must_use]
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The world, to set up its entities and resources, or to apply what comes from outside the simulation.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// The simulation's schedule, with the world its systems are added for. Its first stage is the app's: it
    /// records where each [`Position`](crate::Position) stands as where it stood when the tick began, before the
    /// stages added here run.
    ///
    /// ```
    /// # use fresnel_app::{App, AppSettings};
    /// # let mut app = App::new(AppSettings::new(0));
    /// # fn movement() {}
    /// let (schedule, world) = app.simulation_mut();
    /// let gameplay = schedule.add_stage("gameplay.simulation");
    /// schedule.add_system(world, gameplay, "physics.movement", movement);
    /// ```
    pub fn simulation_mut(&mut self) -> (&mut Schedule, &mut World) {
        (self.simulation.schedule_mut(), &mut self.world)
    }

    /// The input schedule, with the world its systems are added for.
    ///
    /// A [frame](Self::frame) runs it before each of its ticks, never [`run_ticks`](Self::run_ticks): its
    /// systems read what the player does (actions, the cursor) and [`send`](InputCommands::send) the commands
    /// of the tick about to run. A frame that runs no tick does not run it: what happened waits for the next
    /// tick.
    pub fn input_mut(&mut self) -> (&mut Schedule, &mut World) {
        (&mut self.input, &mut self.world)
    }

    /// The presentation's schedule, with the world its systems are added for.
    pub fn presentation_mut(&mut self) -> (&mut Schedule, &mut World) {
        (&mut self.presentation, &mut self.world)
    }

    /// Adds `hook`, run on the world each time a [frame](Self::frame) is about to run a [`Phase`]: before each
    /// run of the input schedule, and before the presentation. Hooks run in the order added.
    ///
    /// For engine crates whose resources read differently in each phase, such as input actions, whose presses
    /// count since the previous tick in the input schedule and since the previous frame in the presentation.
    pub fn add_phase_hook(&mut self, hook: PhaseHook) {
        self.phase_hooks.push(hook);
    }

    /// The number of the next tick to run, which is also the number of ticks run so far.
    #[must_use]
    pub fn next_tick(&self) -> u64 {
        self.simulation.next_tick()
    }

    /// Starts the random number stream `S` from the app's seed, as the resource [`RngStream<S>`]. Starting a
    /// stream again restarts its sequence.
    pub fn add_rng_stream<S: RngStreamName>(&mut self) {
        set_resource(&mut self.world, RngStream::<S>::new(self.seed));
    }

    /// Lets the simulation receive input commands of type `C`, as the resource [`InputCommands<C>`]. Does
    /// nothing if it already does.
    pub fn add_input_stream<C: Send + Sync + 'static>(&mut self) {
        if self.world.resource::<InputCommands<C>>().is_none() {
            self.world.insert_resource(InputCommands::<C>::new());
            self.simulation.add_tick_hook(input::begin_tick::<C>);
        }
    }

    /// Lets the simulation report events of type `E`, as the resource [`TickEvents<E>`]: read in their tick by the
    /// simulation, and over the frame's ticks by the presentation. Does nothing if it already does.
    pub fn add_tick_events<E: Send + Sync + 'static>(&mut self) {
        if self.world.resource::<TickEvents<E>>().is_none() {
            self.world.insert_resource(TickEvents::<E>::default());
            self.simulation.add_tick_hook(tick_events::begin_tick::<E>);
            self.add_phase_hook(tick_events::begin_phase::<E>);
        }
    }

    /// Sends `command` to the simulation: the next tick sees it in [`InputCommands<C>`], and no other tick
    /// does. Systems of the input schedule send theirs through `ResMut<InputCommands<C>>` instead.
    ///
    /// # Panics
    ///
    /// If the app does not receive commands of type `C`: see [`add_input_stream`](Self::add_input_stream).
    pub fn send_input<C: Send + Sync + 'static>(&mut self, command: C) {
        self.world
            .resource_mut::<InputCommands<C>>()
            .unwrap_or_else(|| {
                panic!(
                    "no input stream for `{}`: call `App::add_input_stream` first",
                    any::type_name::<C>()
                )
            })
            .send(command);
    }

    /// Runs `count` simulation ticks back to back, without presentation and without waiting for real time:
    /// the headless runner of tests, replays and tools.
    ///
    /// # Errors
    ///
    /// [`Error::MissingResource`] if a simulation system needs a resource the world does not hold. The tick
    /// that failed and the ticks after it do not run.
    ///
    /// # Panics
    ///
    /// If a system panics (see [`Schedule::run`]).
    pub fn run_ticks(&mut self, count: u64, jobs: &JobSystem) -> Result<(), Error> {
        (0..count).try_for_each(|_| self.simulation.step(&mut self.world, jobs))
    }

    /// Runs one frame that lasted `elapsed` in real time: for each simulation tick that falls due (see
    /// [`FixedTimestep`]), the input schedule then the tick; then the presentation once, with [`FrameTime`] set.
    ///
    /// A windowed game calls it once per displayed frame; a dedicated server calls it in a loop that sleeps
    /// until the next tick, without input or presentation systems.
    ///
    /// # Errors
    ///
    /// [`Error::MissingResource`] if a system needs a resource the world does not hold. The frame stops there:
    /// the ticks after the one that failed are lost, and the presentation does not run.
    ///
    /// # Panics
    ///
    /// If a system panics (see [`Schedule::run`]).
    pub fn frame(&mut self, elapsed: Duration, jobs: &JobSystem) -> Result<FrameSteps, Error> {
        profile_scope!("app.frame");
        let steps = self.timestep.advance(elapsed);
        if steps.dropped_ticks > 0 {
            self.report_fell_behind(steps.dropped_ticks);
        }
        for _ in 0..steps.ticks {
            self.run_input(jobs)?;
            self.simulation.step(&mut self.world, jobs)?;
        }
        set_resource(
            &mut self.world,
            FrameTime::new(steps.interpolation, elapsed.as_secs_f32()),
        );
        self.run_phase_hooks(Phase::Presentation);
        self.presentation.run(&mut self.world, jobs)?;
        Ok(steps)
    }

    /// Runs the input schedule, for the tick about to run.
    fn run_input(&mut self, jobs: &JobSystem) -> Result<(), Error> {
        profile_scope!("app.input");
        self.run_phase_hooks(Phase::Input);
        self.input.run(&mut self.world, jobs)
    }

    fn run_phase_hooks(&mut self, phase: Phase) {
        for hook in &self.phase_hooks {
            hook(&mut self.world, phase);
        }
    }

    fn report_fell_behind(&self, dropped_ticks: u64) {
        profile_count!("app.dropped_ticks", dropped_ticks);
        log_every!(
            FELL_BEHIND_REPORT_INTERVAL,
            Level::Warn,
            "simulation behind real time: dropped {dropped_ticks} ticks ({:.0} ms of game time)",
            dropped_ticks as f32 * self.timestep.step_secs() * MILLIS_PER_SEC
        );
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use fresnel_core::math::Vec3;
    use fresnel_ecs::{Query, Res, ResMut, Resource};

    use super::*;
    use crate::Position;

    /// Tick rate of the tests: a tick lasts 20 ms, a whole number of nanoseconds.
    const TICK_RATE_HZ: u32 = 50;
    /// Duration of a tick at [`TICK_RATE_HZ`].
    const TICK: Duration = Duration::from_millis(20);

    /// The command the input schedule of [`app_with_input`] sends before each tick.
    const INPUT_COMMAND: u32 = 42;

    /// What the systems and phase hooks of a test saw, tick by tick and frame by frame.
    #[derive(Default)]
    struct Seen {
        ticks: Vec<u64>,
        commands: Vec<(u64, u32)>,
        interpolations: Vec<f32>,
        phases: Vec<Phase>,
    }
    impl Resource for Seen {}

    fn jobs() -> JobSystem {
        JobSystem::with_worker_count(NonZeroUsize::MIN).expect("the OS creates a worker thread")
    }

    /// An app whose simulation records the ticks and the `u32` commands it sees, and whose presentation
    /// records the interpolation factors.
    fn recording_app() -> App {
        let mut app = App::new(AppSettings {
            tick_rate_hz: NonZeroU32::new(TICK_RATE_HZ).expect("not zero"),
            ..AppSettings::new(0)
        });
        app.world_mut().insert_resource(Seen::default());
        app.add_input_stream::<u32>();
        let (schedule, world) = app.simulation_mut();
        let stage = schedule.add_stage("test.simulation");
        schedule.add_system(
            world,
            stage,
            "test.record_tick",
            |time: Res<SimulationTime>,
             commands: Res<InputCommands<u32>>,
             mut seen: ResMut<Seen>| {
                seen.ticks.push(time.tick());
                let tick = time.tick();
                seen.commands
                    .extend(commands.current().map(|&command| (tick, command)));
            },
        );
        let (schedule, world) = app.presentation_mut();
        let stage = schedule.add_stage("test.presentation");
        schedule.add_system(
            world,
            stage,
            "test.record_frame",
            |frame: Res<FrameTime>, mut seen: ResMut<Seen>| {
                seen.interpolations.push(frame.interpolation());
            },
        );
        app
    }

    /// A [`recording_app`] whose input schedule sends [`INPUT_COMMAND`] before each tick, and whose phase hook
    /// records the phases.
    fn app_with_input() -> App {
        let mut app = recording_app();
        app.add_phase_hook(|world, phase| {
            if let Some(seen) = world.resource_mut::<Seen>() {
                seen.phases.push(phase);
            }
        });
        let (schedule, world) = app.input_mut();
        let stage = schedule.add_stage("test.input");
        schedule.add_system(
            world,
            stage,
            "test.send",
            |mut commands: ResMut<InputCommands<u32>>| commands.send(INPUT_COMMAND),
        );
        app
    }

    fn seen(app: &App) -> &Seen {
        app.world()
            .resource::<Seen>()
            .expect("the app holds `Seen`")
    }

    #[test]
    fn a_frame_runs_the_input_schedule_before_each_of_its_ticks() {
        let (mut app, jobs) = (app_with_input(), jobs());
        for elapsed in [TICK / 2, TICK / 2, TICK * 2] {
            app.frame(elapsed, &jobs)
                .expect("the app holds every resource");
        }
        assert_eq!(
            seen(&app).commands,
            [(0, INPUT_COMMAND), (1, INPUT_COMMAND), (2, INPUT_COMMAND)]
        );
        use Phase::{Input, Presentation};
        assert_eq!(
            seen(&app).phases,
            [
                Presentation,
                Input,
                Presentation,
                Input,
                Input,
                Presentation
            ]
        );
    }

    #[test]
    fn run_ticks_runs_neither_the_input_schedule_nor_the_phase_hooks() {
        let (mut app, jobs) = (app_with_input(), jobs());
        app.run_ticks(3, &jobs)
            .expect("the app holds every resource");
        assert!(seen(&app).commands.is_empty());
        assert!(seen(&app).phases.is_empty());
    }

    #[test]
    fn frames_run_the_ticks_due_then_the_presentation_once() {
        let (mut app, jobs) = (recording_app(), jobs());
        let half_tick = TICK / 2;
        for elapsed in [half_tick, half_tick, TICK * 3, half_tick] {
            app.frame(elapsed, &jobs)
                .expect("the app holds every resource");
        }
        assert_eq!(seen(&app).ticks, [0, 1, 2, 3]);
        assert_eq!(seen(&app).interpolations, [0.5, 0.0, 0.0, 0.5]);
        assert_eq!(app.next_tick(), 4);
    }

    #[test]
    fn run_ticks_runs_the_simulation_only() {
        let (mut app, jobs) = (recording_app(), jobs());
        app.run_ticks(3, &jobs)
            .expect("the app holds every resource");
        assert_eq!(seen(&app).ticks, [0, 1, 2]);
        assert!(seen(&app).interpolations.is_empty());
    }

    #[test]
    fn a_command_reaches_the_next_tick_only() {
        let (mut app, jobs) = (recording_app(), jobs());
        app.send_input(7_u32);
        app.send_input(8_u32);
        // A frame too short for a tick: the commands wait for the next tick.
        app.frame(TICK / 2, &jobs)
            .expect("the app holds every resource");
        app.run_ticks(2, &jobs)
            .expect("the app holds every resource");
        app.send_input(9_u32);
        app.run_ticks(2, &jobs)
            .expect("the app holds every resource");
        assert_eq!(seen(&app).commands, [(0, 7), (0, 8), (2, 9)]);
    }

    #[test]
    #[should_panic(expected = "no input stream")]
    fn sending_a_command_without_its_stream_panics() {
        App::new(AppSettings::new(0)).send_input("jump");
    }

    #[test]
    fn a_missing_resource_stops_the_frame_without_counting_the_tick() {
        struct Missing;
        impl Resource for Missing {}
        let (mut app, jobs) = (recording_app(), jobs());
        let (schedule, world) = app.simulation_mut();
        let stage = schedule.add_stage("test.needs_missing");
        schedule.add_system(world, stage, "test.needs_missing", |_: Res<Missing>| {});
        assert!(matches!(
            app.frame(TICK, &jobs),
            Err(Error::MissingResource { .. })
        ));
        assert_eq!(app.next_tick(), 0);
        assert!(seen(&app).interpolations.is_empty());
    }

    #[test]
    fn positions_keep_where_they_stood_when_the_tick_began() {
        /// Meters a mover goes in a tick.
        const STEP_M: f32 = 2.0;
        let (mut app, jobs) = (recording_app(), jobs());
        let mover = app.world_mut().spawn((Position::new(Vec3::ZERO),));
        let (schedule, world) = app.simulation_mut();
        let stage = schedule.add_stage("test.movement");
        schedule.add_system(
            world,
            stage,
            "test.move",
            |mut positions: Query<&mut Position>| {
                for position in positions.iter_mut() {
                    position.current.x += STEP_M;
                }
            },
        );
        app.run_ticks(3, &jobs)
            .expect("the systems have their resources");
        let position = app
            .world()
            .get::<Position>(mover)
            .expect("the mover is alive");
        assert_eq!(position.previous(), Vec3::new(2.0 * STEP_M, 0.0, 0.0));
        assert_eq!(position.current, Vec3::new(3.0 * STEP_M, 0.0, 0.0));
    }
}
