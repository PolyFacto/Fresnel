//! Balls moved at each tick of the simulation, with their tuning kept in step with the game's files and the static
//! world, and what happens to them reported to the game (ADR 0056).

use fresnel_app::{App, Position, SimulationTime};
use fresnel_assets::{
    Asset, Assets, Handle, Surfaces, VirtualFileSystem, VirtualPath, update_assets,
};
use fresnel_ecs::{Entity, Query, Res, ResMut, Resource, World};
use fresnel_script::{register_component, register_events};

use crate::scripting::{EVENTS, report_events};
use crate::trigger::cross_triggers;
use crate::{
    Ball, BallEvent, BallSettings, BallTuning, StaticWorld, Trigger, TriggerEvents,
    add_static_world,
};

/// Name of the simulation stage keeping the balls' tuning in step with their files and the static world, and of
/// its system.
const BALL_TUNING: &str = "physics.ball_tuning";
/// Name of the simulation stage moving the balls, and of its system.
const BALLS: &str = "physics.balls";
/// Name of the simulation stage finding the balls crossing trigger zones, and of its system.
const TRIGGERS: &str = "physics.triggers";
/// Name of the presentation stage loading and reloading the balls' files.
const BALL_FILES: &str = "physics.ball_files";
/// Names of the systems of [`BALL_FILES`].
const BALL_SETTINGS_FILE: &str = "physics.ball_settings_file";
const SURFACES_FILE: &str = "physics.surfaces_file";

/// The files the balls' tuning is read from.
struct BallFiles {
    settings: Handle<BallSettings>,
    surfaces: Handle<Surfaces>,
}

impl Resource for BallFiles {}

/// What happened to the balls during the running tick, a resource: each [`BallEvent`] with its ball, in order.
/// Systems of the game's stages, added after [`add_balls`], read them in the tick they happen; the next tick
/// replaces them.
#[derive(Debug, Default)]
pub struct BallEvents {
    events: Vec<(Entity, BallEvent)>,
}

impl Resource for BallEvents {}

impl BallEvents {
    /// The events of the running tick, each with its ball, in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &(Entity, BallEvent)> {
        self.events.iter()
    }
}

/// Adds balls to `app`: every entity with a [`Ball`] and a `Position` (its center) is moved at each tick of the
/// simulation, on the [`StaticWorld`] ([`add_static_world`], added first if the app lacks it), with a
/// [`BallTuning`] read from `settings` (the ball's [`BallSettings`], `physics/ball.ron` by convention) and
/// `surfaces` (the game's [`Surfaces`], `physics/surfaces.ron`), in the app's `VirtualFileSystem`. Both are loaded
/// and reloaded once per frame; balls wait where they are until both are loaded. What happens to them is in the
/// [`BallEvents`] resource; the balls entering and leaving [`Trigger`] zones, in the [`TriggerEvents`] resource.
///
/// Scripts see balls and zones (`Ball`, `Trigger`), and handle their events (`on_ball_shot`, `on_ball_contact`,
/// `on_ball_rest`, `on_trigger_entered`, `on_trigger_left`).
///
/// Call it before adding the game's simulation stages and scripts: they then see the balls moved, and their
/// events, in the tick, and their shots and pushes move the balls from the next tick. Calling it again does
/// nothing.
pub fn add_balls(app: &mut App, settings: &VirtualPath, surfaces: &VirtualPath) {
    if app.world().resource::<BallTuning>().is_some() {
        return;
    }
    add_static_world(app);
    let world = app.world_mut();
    let files = BallFiles {
        settings: load(world, settings),
        surfaces: load(world, surfaces),
    };
    world.insert_resource(files);
    world.insert_resource(BallTuning::default());
    world.insert_resource(BallEvents::default());
    world.insert_resource(TriggerEvents::default());
    register_component::<Ball>(world);
    register_component::<Trigger>(world);
    register_events(world, report_events, &EVENTS);
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage(BALL_TUNING);
    schedule.add_system(world, stage, BALL_TUNING, update_tuning);
    let stage = schedule.add_stage(BALLS);
    schedule.add_system(world, stage, BALLS, move_balls);
    let stage = schedule.add_stage(TRIGGERS);
    schedule.add_system(world, stage, TRIGGERS, cross_triggers);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage(BALL_FILES);
    schedule.add_system(
        world,
        stage,
        BALL_SETTINGS_FILE,
        update_assets::<BallSettings>,
    );
    schedule.add_system(world, stage, SURFACES_FILE, update_assets::<Surfaces>);
}

/// Loads the asset of `path` from the world's file system, into its `Assets<T>`, added if it lacks them.
fn load<T: Asset>(world: &mut World, path: &VirtualPath) -> Handle<T> {
    let mut assets = world.remove_resource::<Assets<T>>().unwrap_or_default();
    let files = world
        .resource::<VirtualFileSystem>()
        .expect("add_static_world adds a file system");
    let handle = assets.load(files, path);
    world.insert_resource(assets);
    handle
}

/// Keeps the balls' tuning in step with their files and the static world.
fn update_tuning(
    files: Res<BallFiles>,
    settings: Res<Assets<BallSettings>>,
    surfaces: Res<Assets<Surfaces>>,
    world: Res<StaticWorld>,
    mut tuning: ResMut<BallTuning>,
) {
    tuning.update(
        settings.get(files.settings),
        surfaces.get(files.surfaces),
        &world,
    );
}

/// Moves every ball for the tick, recording what happens to it.
fn move_balls(
    time: Res<SimulationTime>,
    world: Res<StaticWorld>,
    tuning: Res<BallTuning>,
    mut events: ResMut<BallEvents>,
    mut balls: Query<(Entity, &mut Ball, &mut Position)>,
) {
    let events = &mut events.events;
    events.clear();
    for (entity, ball, position) in balls.iter_mut() {
        ball.advance(
            &mut position.current,
            &world,
            &tuning,
            time.step_secs(),
            &mut |event| events.push((entity, event)),
        );
    }
}
