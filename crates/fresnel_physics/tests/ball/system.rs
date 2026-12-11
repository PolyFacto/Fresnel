//! Balls moved by `add_balls` in a headless app, with their tuning read from the tests' content.

use std::time::{Duration, Instant};

use fresnel_app::{App, AppSettings, Position, Turn};
use fresnel_assets::{Assets, CollisionMesh, VirtualFileSystem, VirtualPath};
use fresnel_core::math::Vec3;
use fresnel_ecs::Entity;
use fresnel_jobs::JobSystem;
use fresnel_physics::{
    Ball, BallEvent, BallEvents, BallTuning, Crossing, StaticCollider, Trigger, TriggerEvent,
    TriggerEvents, add_balls,
};

use crate::content::TICK_SECS;
use crate::kit::BALL_RADIUS_M;
use crate::world::floor;

/// The tests' content: their ball and their surfaces.
const CONTENT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ball/content");

/// Longest wait for the ball's files to load, in real time: they take milliseconds.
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

#[test]
fn a_ball_waits_for_its_files_then_rests_and_rolls_when_shot() {
    let jobs = JobSystem::new().expect("the OS creates the worker threads");
    let mut app = App::new(AppSettings::new(0));
    let mut content = VirtualFileSystem::new();
    content
        .mount_directory("tests", CONTENT_DIR)
        .expect("the tests' content is in the repository");
    app.world_mut().insert_resource(content);
    let path = |path| VirtualPath::new(path).expect("the path is valid");
    add_balls(
        &mut app,
        &path("physics/ball.ron"),
        &path("physics/surfaces.ron"),
    );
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
        frame(&mut app, &jobs);
    }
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
