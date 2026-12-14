//! Balls moved at each tick of the simulation, with their tuning kept in step with the game's files and the static
//! world, and what happens to them reported to the game (ADR 0056).

use fresnel_app::{App, Position, SimulationTime, TickEvents};
use fresnel_assets::{
    Asset, Assets, CollisionMesh, Handle, LoadState, Surfaces, VirtualPath, load_asset,
    update_assets,
};
use fresnel_ecs::{Entity, Query, Res, ResMut, Resource, World};
use fresnel_script::{register_component, register_events};

use crate::scripting::{EVENTS, report_events};
use crate::trigger::cross_triggers;
use crate::{
    Ball, BallEvent, BallSettings, BallTuning, StaticCollider, StaticWorld, Trigger, TriggerEvent,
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

/// What happened to the balls, a resource: each [`BallEvent`] with its ball, in order. Systems of the game's
/// stages, added after [`add_balls`], read those of the running tick ([`current`](TickEvents::current)); the
/// presentation reads those of every tick of its frame ([`of_frame`](TickEvents::of_frame)): a sound for each
/// bounce, at any frame rate.
pub type BallEvents = TickEvents<(Entity, BallEvent)>;

/// Adds balls to `app`: every entity with a [`Ball`] and a `Position` (its center) is moved at each tick of the
/// simulation, on the [`StaticWorld`] ([`add_static_world`], added first if the app lacks it), with a
/// [`BallTuning`] read from `settings` (the ball's [`BallSettings`], `physics/ball.ron` by convention) and
/// `surfaces` (the game's [`Surfaces`], `physics/surfaces.ron`), in the app's `VirtualFileSystem`. Both are loaded
/// and reloaded once per frame; balls wait where they are until both are loaded, and while the collision mesh of
/// any [`StaticCollider`] is still loading: a ball spawned with its level starts on the level, however long it
/// takes to load. A mesh that failed to load holds no ball back. What happens to them is in the
/// [`BallEvents`] resource; the balls entering and leaving [`Trigger`] zones, in the
/// [`TriggerEvents`](crate::TriggerEvents) resource.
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
    app.add_tick_events::<(Entity, BallEvent)>();
    app.add_tick_events::<TriggerEvent>();
    let world = app.world_mut();
    let files = BallFiles {
        settings: load(world, settings),
        surfaces: load(world, surfaces),
    };
    world.insert_resource(files);
    world.insert_resource(BallTuning::default());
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
    load_asset(world, path).expect("add_static_world adds a file system")
}

/// Keeps the balls' tuning in step with their files and the static world, and with whether the world's pieces all
/// have their collision loaded.
fn update_tuning(
    files: Res<BallFiles>,
    settings: Res<Assets<BallSettings>>,
    surfaces: Res<Assets<Surfaces>>,
    (world, meshes): (Res<StaticWorld>, Res<Assets<CollisionMesh>>),
    colliders: Query<&StaticCollider>,
    mut tuning: ResMut<BallTuning>,
) {
    // A mesh that failed to load is left out of the world for good, with its error logged: only those still
    // loading are waited for.
    let is_world_loaded = colliders
        .iter()
        .all(|collider| meshes.state(collider.mesh) != Some(LoadState::Loading));
    tuning.update(
        settings.get(files.settings),
        surfaces.get(files.surfaces),
        &world,
        is_world_loaded,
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
    for (entity, ball, position) in balls.iter_mut() {
        ball.advance(
            &mut position.current,
            &world,
            &tuning,
            time.step_secs(),
            &mut |event| events.send((entity, event)),
        );
    }
}
