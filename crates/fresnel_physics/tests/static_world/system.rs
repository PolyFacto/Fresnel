//! The static world kept in step with its pieces by `add_static_world`, in a headless app.

use fresnel_app::{App, AppSettings, Position, Turn};
use std::time::{Duration, Instant};

use fresnel_assets::{Assets, CollisionMesh, VirtualFileSystem, VirtualPath, load_asset};
use fresnel_core::math::{Ray, Vec3};
use fresnel_jobs::JobSystem;
use fresnel_physics::{StaticCollider, StaticWorld, add_collision_meshes, add_static_world};

use crate::kit::{FELT_M, Kit, Piece};

/// Where a ray straight down from above `place` meets the world.
fn ground_under(app: &App, place: Vec3) -> Option<Vec3> {
    let world = app
        .world()
        .resource::<StaticWorld>()
        .expect("the app has a static world");
    let above = Vec3::new(place.x, place.y, 10.0);
    world
        .cast_ray(Ray::new(above, -Vec3::Z))
        .map(|hit| hit.point)
}

/// How long a collision mesh of the kit may take to load from the disk.
const LOAD_TIMEOUT: Duration = Duration::from_secs(10);

fn tick(app: &mut App, jobs: &JobSystem) {
    app.run_ticks(1, jobs).expect("the bake has what it reads");
}

#[test]
fn the_world_follows_its_pieces_tick_by_tick() {
    let jobs = JobSystem::new().expect("the OS creates the worker threads");
    let kit = Kit::load();
    let mut app = App::new(AppSettings::new(0));
    add_static_world(&mut app);
    let world = app.world_mut();
    let mesh = world
        .resource_mut::<Assets<CollisionMesh>>()
        .expect("added by add_static_world")
        .add(kit.mesh(Piece::Slope).clone());
    let piece = world.spawn((
        StaticCollider { mesh },
        Position::new(Vec3::new(5.0, 0.0, 0.0)),
        Turn::new(0),
    ));
    // Nothing before the first tick, then the slope, rising along +Y.
    assert_eq!(ground_under(&app, Vec3::new(5.0, 0.4, 0.0)), None);
    tick(&mut app, &jobs);
    let rising = ground_under(&app, Vec3::new(5.0, 0.4, 0.0)).expect("the slope is baked");
    assert!(rising.z > FELT_M + 0.05, "{rising}");

    // Turned around, it rises along -Y.
    *app.world_mut()
        .get_mut::<Turn>(piece)
        .expect("the piece is turned") = Turn::new(2);
    tick(&mut app, &jobs);
    let falling = ground_under(&app, Vec3::new(5.0, 0.4, 0.0)).expect("the slope is baked again");
    assert!(falling.z < FELT_M + 0.05, "{falling}");

    // Moved, it is no longer where it was.
    app.world_mut()
        .get_mut::<Position>(piece)
        .expect("the piece stands somewhere")
        .teleport(Vec3::new(-5.0, 0.0, 0.0));
    tick(&mut app, &jobs);
    assert_eq!(ground_under(&app, Vec3::new(5.0, 0.4, 0.0)), None);
    assert!(ground_under(&app, Vec3::new(-5.0, 0.4, 0.0)).is_some());

    // Removed, nothing is left.
    app.world_mut().despawn(piece).expect("the piece exists");
    tick(&mut app, &jobs);
    assert_eq!(ground_under(&app, Vec3::new(-5.0, 0.4, 0.0)), None);
}

#[test]
fn collision_meshes_load_in_an_app_that_does_not_simulate_them() {
    let jobs = JobSystem::new().expect("the OS creates the worker threads");
    let mut app = App::new(AppSettings::new(0));
    let mut files = VirtualFileSystem::new();
    files
        .mount_directory("kit", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/kit"))
        .expect("the kit's files are in the repository");
    app.world_mut().insert_resource(files);
    add_collision_meshes(&mut app);
    add_collision_meshes(&mut app);
    add_static_world(&mut app);
    let path = VirtualPath::new("straight.fcol").expect("a valid path");
    let mesh = load_asset::<CollisionMesh>(app.world_mut(), &path).expect("a file system");
    let start = Instant::now();
    while app
        .world()
        .resource::<Assets<CollisionMesh>>()
        .and_then(|meshes| meshes.get(mesh))
        .is_none()
    {
        assert!(start.elapsed() < LOAD_TIMEOUT, "the mesh did not load");
        app.frame(Duration::ZERO, &jobs)
            .expect("the loads have what they read");
    }
}
