//! Balls moved by `add_balls` in a headless app, with their tuning read from the tests' content.

use std::time::{Duration, Instant};

use fresnel_app::{App, AppSettings, Position, Turn};
use fresnel_assets::{Assets, CollisionMesh, VirtualFileSystem, VirtualPath, load_asset};
use fresnel_core::math::Vec3;
use fresnel_ecs::Entity;
use fresnel_jobs::JobSystem;
use fresnel_physics::{
    Ball, BallEvent, BallEvents, BallTuning, Crossing, StaticCollider, Trigger, TriggerEvent,
    TriggerEvents, add_balls,
};

use crate::ROUNDING;
use crate::content::TICK_SECS;
use crate::kit::{BALL_RADIUS_M, FELT_M};
use crate::world::floor;

/// The tests' content: their ball and their surfaces.
const CONTENT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ball/content");
/// The test kit's collision files.
const KIT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/kit");

/// Longest wait for the ball's files and the pieces' collision to load, in real time: they take milliseconds.
const LOAD_TIMEOUT: Duration = Duration::from_secs(10);
/// Most frames a ball is given to come to rest.
const MAX_FRAMES: usize = 600;

/// A frame of one tick.
fn frame(app: &mut App, jobs: &JobSystem) {
    app.frame(Duration::from_secs_f32(TICK_SECS), jobs)
        .expect("the systems have what they read");
}

/// What happened until a ball came to rest.
#[derive(Default)]
struct Happened {
    balls: Vec<(Entity, BallEvent)>,
    triggers: Vec<TriggerEvent>,
}

/// Runs frames until `ball` comes to rest; returns what happened meanwhile.
fn until_rest(app: &mut App, jobs: &JobSystem, ball: Entity) -> Happened {
    let mut happened = Happened::default();
    for _ in 0..MAX_FRAMES {
        frame(app, jobs);
        let world = app.world();
        let events = world.resource::<BallEvents>().expect("added by add_balls");
        happened.balls.extend(events.current().copied());
        let crossings = world
            .resource::<TriggerEvents>()
            .expect("added by add_balls");
        happened.triggers.extend(crossings.current().copied());
        if events
            .current()
            .any(|&event| event == (ball, BallEvent::Rest))
        {
            return happened;
        }
    }
    panic!("the ball never comes to rest");
}

fn center(app: &App, ball: Entity) -> Vec3 {
    app.world()
        .get::<Position>(ball)
        .expect("the ball stands somewhere")
        .current
}

/// A headless app with balls, their tuning read from the tests' content, and the test kit's collision files.
fn app_with_balls() -> App {
    let mut app = App::new(AppSettings::new(0));
    let mut content = VirtualFileSystem::new();
    content
        .mount_directory("tests", CONTENT_DIR)
        .expect("the tests' content is in the repository");
    content
        .mount_directory("kit", KIT_DIR)
        .expect("the kit's files are in the repository");
    app.world_mut().insert_resource(content);
    add_balls(
        &mut app,
        &path("physics/ball.ron"),
        &path("physics/surfaces.ron"),
    );
    app
}

fn path(path: &str) -> VirtualPath {
    VirtualPath::new(path).expect("the path is valid")
}

/// Runs frames until balls can roll: their files, and the collision of every piece, are loaded.
fn until_ready(app: &mut App, jobs: &JobSystem) {
    let loading = Instant::now();
    while !app
        .world()
        .resource::<BallTuning>()
        .expect("added by add_balls")
        .is_ready()
    {
        assert!(
            loading.elapsed() < LOAD_TIMEOUT,
            "the ball's files never load"
        );
        frame(app, jobs);
    }
}

#[test]
fn a_ball_waits_for_its_files_then_rests_and_rolls_when_shot() {
    let jobs = JobSystem::new().expect("the OS creates the worker threads");
    let mut app = app_with_balls();
    let world = app.world_mut();
    let mesh = world
        .resource_mut::<Assets<CollisionMesh>>()
        .expect("added by add_balls")
        .add(floor("felt", 0.0));
    world.spawn((
        StaticCollider { mesh },
        Position::new(Vec3::ZERO),
        Turn::new(0),
    ));
    let start = Vec3::new(0.0, 0.0, BALL_RADIUS_M);
    let ball = world.spawn((Ball::new(), Position::new(start)));
    // A thin zone across the ball's path: a tick moves the ball less than its width.
    let zone = world.spawn((
        Trigger::new(Vec3::new(0.05, 1.0, 1.0)),
        Position::new(Vec3::new(0.075, 0.0, 0.0)),
    ));

    until_ready(&mut app, &jobs);
    let settled = until_rest(&mut app, &jobs, ball);
    assert_eq!(center(&app, ball), start);
    assert!(
        settled.triggers.is_empty(),
        "the ball stood outside the zone"
    );

    app.world_mut()
        .get_mut::<Ball>(ball)
        .expect("the ball is a ball")
        .shoot(Vec3::new(1.0, 0.0, 0.0));
    let rolled = until_rest(&mut app, &jobs, ball);
    let rest = center(&app, ball);
    assert!(rest.x > start.x + 0.1, "the ball rolled to {rest}");
    assert_eq!(rest.z, start.z);
    assert_eq!(rolled.balls.first(), Some(&(ball, BallEvent::Shot)));
    let crossing = |crossing| TriggerEvent {
        trigger: zone,
        ball,
        crossing,
    };
    assert_eq!(
        rolled.triggers,
        [crossing(Crossing::Entered), crossing(Crossing::Left)],
        "the ball rolled through the zone"
    );
}

#[test]
fn a_ball_spawned_with_its_level_rests_where_it_was_put_however_long_the_level_loads() {
    let jobs = JobSystem::new().expect("the OS creates the worker threads");
    // Ticks run before the frame that starts loading the level: a level slower and slower to load.
    for ticks_before_loading in [0, 1, 30] {
        let mut app = app_with_balls();
        // The ball's files first: only the level is waited for.
        until_ready(&mut app, &jobs);
        let mesh = load_asset::<CollisionMesh>(app.world_mut(), &path("straight.fcol"))
            .expect("the app has a file system");
        let world = app.world_mut();
        world.spawn((
            StaticCollider { mesh },
            Position::new(Vec3::ZERO),
            Turn::new(0),
        ));
        let start = Vec3::new(0.0, 0.0, FELT_M + BALL_RADIUS_M);
        let ball = world.spawn((Ball::new(), Position::new(start)));

        app.run_ticks(ticks_before_loading, &jobs)
            .expect("the systems have what they read");
        // A frame first: its tick sees the level, which the tuning, ready since the ball's files loaded, then
        // waits for.
        frame(&mut app, &jobs);
        until_ready(&mut app, &jobs);
        let settled = until_rest(&mut app, &jobs, ball);
        let rest = center(&app, ball);
        assert!(
            rest.distance(start) < ROUNDING,
            "after {ticks_before_loading} ticks without its level, it rests at {rest}, not at {start}"
        );
        assert_eq!(settled.balls, [(ball, BallEvent::Rest)]);
    }
}
