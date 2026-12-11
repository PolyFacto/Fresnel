//! Balls moved by `add_balls` in a headless app, with their tuning read from the tests' content.

use std::time::{Duration, Instant};

use fresnel_app::{App, AppSettings, Position, Turn};
use fresnel_assets::{Assets, CollisionMesh, VirtualFileSystem, VirtualPath};
use fresnel_core::math::Vec3;
use fresnel_ecs::Entity;
use fresnel_jobs::JobSystem;
use fresnel_physics::{Ball, BallEvent, BallEvents, BallTuning, StaticCollider, add_balls};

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

/// Runs frames until `ball` comes to rest.
fn until_rest(app: &mut App, jobs: &JobSystem, ball: Entity) {
    for _ in 0..MAX_FRAMES {
        frame(app, jobs);
        let events = app
            .world()
            .resource::<BallEvents>()
            .expect("added by add_balls");
        if events.iter().any(|&event| event == (ball, BallEvent::Rest)) {
            return;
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
    until_rest(&mut app, &jobs, ball);
    assert_eq!(center(&app, ball), start);

    app.world_mut()
        .get_mut::<Ball>(ball)
        .expect("the ball is a ball")
        .shoot(Vec3::new(1.0, 0.0, 0.0));
    until_rest(&mut app, &jobs, ball);
    let rest = center(&app, ball);
    assert!(rest.x > start.x + 0.1, "the ball rolled to {rest}");
    assert_eq!(rest.z, start.z);
}
