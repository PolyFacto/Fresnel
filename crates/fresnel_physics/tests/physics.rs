//! Tests of the physics: how the moving bodies stop and slide against static and moving bodies,
//! how they fall, land, jump and pass under one another at different heights, what the sensors
//! find, and that a tick gives the same result when it is replayed, whatever the size of the cells
//! of the index and the order the ECS stores the bodies in.

use fresnel_ecs::{Component, Entity, Schedule, Snapshot, World};
use fresnel_jobs::{JobConfig, JobSystem};
use fresnel_math::{Vec2, WorldPos};
use fresnel_physics::{
    Collider, Gravity, Physics, PhysicsConfig, Sensor, Shape, Velocity, move_bodies, update_sensors,
};
use fresnel_spatial::{Position, SpatialConfig};

/// One tenth of a tile per tick, at 60 ticks per second.
const SPEED: f32 = 6.0;

/// How close a body stops to what it meets, at most.
const CONTACT: f32 = 0.01;

/// A world, and the schedule that runs the physics on it, one tick at a time.
struct Sim {
    world: World,
    schedule: Schedule,
    jobs: JobSystem,
}

impl Sim {
    /// A world with the physics, whose index has cells of the default size.
    fn new() -> Self {
        Self::with_config(SpatialConfig::default())
    }

    /// A world with the physics, whose index has cells of `cell_size` tiles.
    fn with_cell_size(cell_size: f32) -> Self {
        Self::with_config(SpatialConfig { cell_size })
    }

    fn with_config(config: SpatialConfig) -> Self {
        let mut world = World::new();
        world.insert_resource(Physics::new(config, PhysicsConfig::default()));
        let mut schedule = Schedule::new();
        schedule.add_system(move_bodies).add_system(update_sensors);
        Self {
            world,
            schedule,
            jobs: JobSystem::new(JobConfig::default()).unwrap(),
        }
    }

    /// Runs `count` ticks.
    fn run(&mut self, count: usize) {
        for _ in 0..count {
            self.schedule.run(&mut self.world, &self.jobs);
        }
    }

    /// A static body of shape `shape` at `point`.
    fn wall(&mut self, point: Vec2, shape: Shape) -> Entity {
        self.world
            .spawn((Position::new(at(point)), Collider::new(shape)))
    }

    /// A moving body of shape `shape` at `point`, at `velocity` tiles per second.
    fn mover(&mut self, point: Vec2, shape: Shape, velocity: Vec2) -> Entity {
        self.world.spawn((
            Position::new(at(point)),
            Collider::new(shape),
            Velocity(velocity),
        ))
    }

    /// A sensor of shape `shape` at `point`, which is not a body.
    fn sensor(&mut self, point: Vec2, shape: Shape) -> Entity {
        self.world
            .spawn((Position::new(at(point)), Sensor::new(shape)))
    }

    /// The point of `entity` on the ground plane.
    fn point(&self, entity: Entity) -> Vec2 {
        self.world
            .get::<Position>(entity)
            .unwrap()
            .current
            .0
            .truncate()
    }

    /// A static rectangle of `size` at `point`, rising `height` from `z`: a floor, a platform or
    /// a bridge.
    fn floor(&mut self, point: Vec2, size: Vec2, z: f32, height: f32) -> Entity {
        self.world.spawn((
            Position::new(WorldPos(point.extend(z))),
            Collider::new(Shape::rect(size)).with_height(height),
        ))
    }

    /// A character that gravity pulls down, at `point` and the height `z`, at `velocity` tiles
    /// per second on the ground plane.
    fn faller(&mut self, point: Vec2, z: f32, velocity: Vec2) -> Entity {
        self.world.spawn((
            Position::new(WorldPos(point.extend(z))),
            Collider::new(character()).with_height(CHARACTER_HEIGHT),
            Velocity(velocity),
            Gravity::default(),
        ))
    }

    /// The height of `entity`.
    fn z(&self, entity: Entity) -> f32 {
        self.world.get::<Position>(entity).unwrap().current.0.z
    }

    /// The gravity of `entity`.
    fn gravity(&self, entity: Entity) -> Gravity {
        *self.world.get::<Gravity>(entity).unwrap()
    }

    /// The gravity of every entity that has one, sorted by entity.
    fn gravities(&mut self) -> Vec<(Entity, Gravity)> {
        let mut gravities: Vec<_> = self
            .world
            .query::<(Entity, &Gravity)>()
            .map(|(entity, gravity)| (entity, *gravity))
            .collect();
        gravities.sort_unstable_by_key(|&(entity, _)| entity);
        gravities
    }

    /// Makes `entity` jump at `speed`, and returns whether it did.
    fn jump(&mut self, entity: Entity, speed: f32) -> bool {
        self.world.get_mut::<Gravity>(entity).unwrap().jump(speed)
    }

    /// Every body, sorted by entity: its shape, its point, the height of its position, and how
    /// high it rises.
    fn bodies(&mut self) -> Vec<(Entity, Shape, Vec2, f32, f32)> {
        let mut bodies: Vec<_> = self
            .world
            .query::<(Entity, &Position, &Collider)>()
            .map(|(entity, position, collider)| {
                let at = position.current.0;
                (entity, collider.shape, at.truncate(), at.z, collider.height)
            })
            .collect();
        bodies.sort_unstable_by_key(|&(entity, ..)| entity);
        bodies
    }

    /// The sensor of `entity`.
    fn sensed(&self, entity: Entity) -> &Sensor {
        self.world.get::<Sensor>(entity).unwrap()
    }

    /// The point of every body, sorted by entity.
    fn points(&mut self) -> Vec<(Entity, Vec2)> {
        let mut points: Vec<_> = self
            .world
            .query::<(Entity, &Position, &Collider)>()
            .map(|(entity, position, _)| (entity, position.current.0.truncate()))
            .collect();
        points.sort_unstable_by_key(|&(entity, _)| entity);
        points
    }

    /// The shape of every body, sorted by entity.
    fn shapes(&mut self) -> Vec<Shape> {
        let mut shapes: Vec<_> = self
            .world
            .query::<(Entity, &Collider)>()
            .map(|(entity, collider)| (entity, collider.shape))
            .collect();
        shapes.sort_unstable_by_key(|&(entity, _)| entity);
        shapes.into_iter().map(|(_, shape)| shape).collect()
    }
}

/// The world position of `point`, on the ground.
fn at(point: Vec2) -> WorldPos {
    WorldPos(point.extend(0.0))
}

/// A small generator of pseudo-random numbers, so that each run tests the same worlds.
struct Lcg(u64);

impl Lcg {
    /// A number between `low` and `high`.
    fn between(&mut self, low: f32, high: f32) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        #[expect(clippy::cast_precision_loss, reason = "24 bits fit in an f32")]
        let unit = (self.0 >> 40) as f32 / (1u64 << 24) as f32;
        low + unit * (high - low)
    }
}

/// How far the shapes `a` at `a_point` and `b` at `b_point` are apart: negative when they
/// overlap. Written apart from the crate, as a check of it.
fn gap(a: Shape, a_point: Vec2, b: Shape, b_point: Vec2) -> f32 {
    let parts = |shape| match shape {
        Shape::Circle { radius } => (Vec2::ZERO, radius),
        Shape::Rect { half_size } => (half_size, 0.0),
    };
    let ((a_half, a_radius), (b_half, b_radius)) = (parts(a), parts(b));
    let excess = (a_point - b_point).abs() - (a_half + b_half);
    let outside = excess.max(Vec2::ZERO).length();
    let inside = excess.x.max(excess.y).min(0.0);
    outside + inside - (a_radius + b_radius)
}

fn character() -> Shape {
    Shape::circle(0.5)
}

/// How high a character rises, in tiles.
const CHARACTER_HEIGHT: f32 = 1.8;

/// How much two bodies may share of their heights without colliding, in tiles.
const HEIGHT_SKIN: f32 = 1.0e-3;

/// Whether the heights from `a_z` up by `a_height` and from `b_z` up by `b_height` overlap by
/// more than the skin. Written apart from the crate, as a check of it.
fn heights_overlap(a_z: f32, a_height: f32, b_z: f32, b_height: f32) -> bool {
    let span = |z: f32, height: f32| {
        if height.is_infinite() {
            (f32::NEG_INFINITY, f32::INFINITY)
        } else {
            (z, z + height)
        }
    };
    let ((a_bottom, a_top), (b_bottom, b_top)) = (span(a_z, a_height), span(b_z, b_height));
    a_bottom < b_top - HEIGHT_SKIN && b_bottom < a_top - HEIGHT_SKIN
}

/// A wall one tile thick and 20 long, along `y`.
fn wall_along_y() -> Shape {
    Shape::rect(Vec2::new(1.0, 20.0))
}

#[test]
fn a_body_stops_against_a_wall() {
    let mut sim = Sim::new();
    sim.wall(Vec2::new(3.0, 0.0), wall_along_y());
    let body = sim.mover(Vec2::ZERO, character(), Vec2::new(SPEED, 0.0));
    sim.run(60);
    let point = sim.point(body);
    assert!(point.x <= 2.0 && point.x > 2.0 - CONTACT, "{point}");
    assert_eq!(point.y, 0.0);
}

#[test]
fn a_body_slides_along_a_wall() {
    let mut sim = Sim::new();
    sim.wall(Vec2::new(3.0, 0.0), wall_along_y());
    let body = sim.mover(Vec2::ZERO, character(), Vec2::new(SPEED, SPEED));
    sim.run(60);
    let point = sim.point(body);
    assert!(point.x <= 2.0 && point.x > 2.0 - CONTACT, "{point}");
    assert!(point.y > 6.0 - CONTACT && point.y <= 6.0, "{point}");
}

#[test]
fn a_body_slides_around_a_round_body() {
    let mut sim = Sim::new();
    sim.wall(Vec2::new(3.0, 0.1), Shape::circle(1.0));
    let body = sim.mover(Vec2::ZERO, character(), Vec2::new(SPEED, 0.0));
    sim.run(120);
    let point = sim.point(body);
    // Pushed aside by the curve of the circle, the body goes round it.
    assert!(point.y < -1.0, "{point}");
    assert!(point.x > 3.0, "{point}");
}

#[test]
fn a_body_stops_in_a_corner() {
    let mut sim = Sim::new();
    sim.wall(Vec2::new(3.0, 0.0), wall_along_y());
    sim.wall(Vec2::new(0.0, 3.0), Shape::rect(Vec2::new(20.0, 1.0)));
    let body = sim.mover(Vec2::ZERO, character(), Vec2::new(SPEED, SPEED * 2.0));
    sim.run(60);
    let point = sim.point(body);
    assert!(point.x <= 2.0 && point.x > 2.0 - CONTACT, "{point}");
    assert!(point.y <= 2.0 && point.y > 2.0 - CONTACT, "{point}");
}

#[test]
fn a_fast_body_does_not_go_through_a_thin_wall() {
    let mut sim = Sim::new();
    sim.wall(Vec2::new(50.0, 0.0), Shape::rect(Vec2::new(0.1, 20.0)));
    // 100 tiles per tick.
    let body = sim.mover(Vec2::ZERO, character(), Vec2::new(6_000.0, 0.0));
    sim.run(2);
    let point = sim.point(body);
    assert!(point.x <= 49.45 && point.x > 49.45 - CONTACT, "{point}");
}

#[test]
fn moving_bodies_stop_each_other() {
    let mut sim = Sim::new();
    let left = sim.mover(Vec2::ZERO, character(), Vec2::new(SPEED, 0.0));
    let right = sim.mover(Vec2::new(5.0, 0.0), character(), Vec2::new(-SPEED, 0.0));
    sim.run(60);
    let (left, right) = (sim.point(left), sim.point(right));
    // The motions of 0.1 tile added up give 2.0 give or take a rounding.
    assert!(left.x <= 2.0 + 1.0e-5 && left.x > 2.0 - CONTACT, "{left}");
    assert!(right.x >= 3.0 && right.x < 3.0 + CONTACT, "{right}");
}

#[test]
fn a_moving_body_does_not_push_another() {
    let mut sim = Sim::new();
    let pusher = sim.mover(Vec2::ZERO, character(), Vec2::new(SPEED, 0.0));
    let still = sim.mover(Vec2::new(3.0, 0.0), character(), Vec2::ZERO);
    sim.run(60);
    assert_eq!(sim.point(still), Vec2::new(3.0, 0.0));
    let point = sim.point(pusher);
    assert!(point.x <= 2.0 && point.x > 2.0 - CONTACT, "{point}");
}

#[test]
fn a_body_that_starts_inside_another_is_pushed_out() {
    let mut sim = Sim::new();
    sim.wall(Vec2::new(0.2, 0.0), Shape::rect(Vec2::ONE));
    let body = sim.mover(Vec2::ZERO, character(), Vec2::ZERO);
    sim.run(1);
    let point = sim.point(body);
    assert!(point.x <= -0.8 && point.x > -0.8 - CONTACT, "{point}");
    assert_eq!(point.y, 0.0);
}

#[test]
fn static_bodies_never_move() {
    let mut sim = Sim::new();
    let a = sim.wall(Vec2::ZERO, Shape::rect(Vec2::ONE));
    let b = sim.wall(Vec2::new(0.5, 0.0), Shape::rect(Vec2::ONE));
    sim.run(10);
    assert_eq!(sim.point(a), Vec2::ZERO);
    assert_eq!(sim.point(b), Vec2::new(0.5, 0.0));
}

#[test]
fn an_entity_without_a_collider_moves_through_walls() {
    let mut sim = Sim::new();
    sim.wall(Vec2::new(3.0, 0.0), wall_along_y());
    let ghost = sim.world.spawn((
        Position::new(WorldPos::ZERO),
        Velocity(Vec2::new(SPEED, 0.0)),
    ));
    sim.run(60);
    let point = sim.point(ghost);
    assert!((point.x - 6.0).abs() < 1.0e-4, "{point}");
}

#[test]
fn the_height_and_the_velocity_stay_as_they_are() {
    let mut sim = Sim::new();
    sim.wall(Vec2::new(3.0, 0.0), wall_along_y());
    let body = sim.world.spawn((
        Position::new(WorldPos::new(0.0, 0.0, 2.5)),
        Collider::new(character()),
        Velocity(Vec2::new(SPEED, 0.0)),
    ));
    sim.run(60);
    let position = sim.world.get::<Position>(body).unwrap();
    assert_eq!(position.current.0.z, 2.5);
    assert_eq!(
        sim.world.get::<Velocity>(body),
        Some(&Velocity(Vec2::new(SPEED, 0.0)))
    );
}

#[test]
fn a_collider_without_a_position_is_ignored() {
    let mut sim = Sim::new();
    sim.world.spawn(Collider::new(wall_along_y()));
    let body = sim.mover(Vec2::ZERO, character(), Vec2::new(SPEED, 0.0));
    sim.run(60);
    assert!((sim.point(body).x - 6.0).abs() < 1.0e-4);
}

#[test]
fn bodies_added_and_removed_between_ticks_are_followed() {
    let mut sim = Sim::new();
    let body = sim.mover(Vec2::ZERO, character(), Vec2::new(SPEED, 0.0));
    sim.run(10);
    let wall = sim.wall(Vec2::new(3.0, 0.0), wall_along_y());
    sim.run(30);
    assert!(sim.point(body).x <= 2.0);
    sim.world.despawn(wall);
    sim.run(30);
    assert!(sim.point(body).x > 4.0);
    sim.world.remove::<Velocity>(body);
    let stopped = sim.point(body);
    sim.run(10);
    assert_eq!(sim.point(body), stopped);
}

/// One moving body in this many of a crowd is fast.
const FAST_EVERY: usize = 10;

/// How much faster the fast bodies of a crowd are: up to 10 tiles per tick.
const FAST_FACTOR: f32 = 50.0;

/// Fills the world of `sim` with `movers` moving circles of random sizes and velocities among
/// `walls` random rectangles, none of them overlapping, over a square of `half` tiles each side
/// of the origin.
fn crowd(sim: &mut Sim, seed: u64, movers: usize, walls: usize, half: f32) {
    let mut random = Lcg(seed);
    let mut placed: Vec<(Shape, Vec2)> = Vec::new();
    let fits = |shape: Shape, point: Vec2, placed: &mut Vec<(Shape, Vec2)>| {
        let free = placed
            .iter()
            .all(|&(other, other_point)| gap(shape, point, other, other_point) > 0.0);
        if free {
            placed.push((shape, point));
        }
        free
    };
    while placed.len() < walls {
        let size = Vec2::new(random.between(0.2, 4.0), random.between(0.2, 4.0));
        let point = Vec2::new(random.between(-half, half), random.between(-half, half));
        if fits(Shape::rect(size), point, &mut placed) {
            sim.wall(point, Shape::rect(size));
        }
    }
    while placed.len() < walls + movers {
        let shape = Shape::circle(random.between(0.1, 0.8));
        let point = Vec2::new(random.between(-half, half), random.between(-half, half));
        let mut velocity = Vec2::new(random.between(-12.0, 12.0), random.between(-12.0, 12.0));
        // A few bodies cross several cells in one tick.
        if (placed.len() - walls).is_multiple_of(FAST_EVERY) {
            velocity *= FAST_FACTOR;
        }
        if fits(shape, point, &mut placed) {
            sim.mover(point, shape, velocity);
        }
    }
}

#[test]
fn bodies_never_overlap_in_a_crowd() {
    for seed in 0..8 {
        let mut sim = Sim::new();
        crowd(&mut sim, seed, 150, 30, 20.0);
        let shapes = sim.shapes();
        for _ in 0..60 {
            sim.run(1);
            let points = sim.points();
            for (i, &(_, a)) in points.iter().enumerate() {
                for (j, &(_, b)) in points.iter().enumerate().skip(i + 1) {
                    let gap = gap(shapes[i], a, shapes[j], b);
                    assert!(
                        gap > -1.0e-4,
                        "seed {seed}: bodies {i} and {j} overlap by {gap}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_size_of_the_cells_does_not_change_the_result() {
    for seed in 0..8 {
        let mut results = Vec::new();
        // With cells of 2 tiles, most rectangles are larger than half a cell, and the fast bodies
        // move farther: they are looked at apart from the index. A cell of 10,000 tiles holds
        // the whole world: the index then finds every body.
        for cell_size in [2.0, 4.0, 10_000.0] {
            let mut sim = Sim::with_cell_size(cell_size);
            crowd(&mut sim, seed, 150, 30, 20.0);
            sim.run(30);
            results.push(sim.points());
        }
        assert_eq!(results[0], results[1], "seed {seed}");
        assert_eq!(results[0], results[2], "seed {seed}");
    }
}

#[test]
fn the_size_of_the_cells_does_not_change_how_overlapping_bodies_are_pushed_out() {
    for seed in 0..8 {
        let mut results = Vec::new();
        for cell_size in [2.0, 4.0, 10_000.0] {
            let mut sim = Sim::with_cell_size(cell_size);
            let mut random = Lcg(seed);
            // Bodies spawned anywhere, most of them overlapping, and barely moving: their pushes
            // go much farther than their motion.
            for _ in 0..20 {
                let size = Vec2::new(random.between(0.2, 6.0), random.between(0.2, 6.0));
                let point = Vec2::new(random.between(-8.0, 8.0), random.between(-8.0, 8.0));
                sim.wall(point, Shape::rect(size));
            }
            for _ in 0..60 {
                let shape = Shape::circle(random.between(0.1, 1.5));
                let point = Vec2::new(random.between(-8.0, 8.0), random.between(-8.0, 8.0));
                let velocity = Vec2::new(random.between(-0.1, 0.1), random.between(-0.1, 0.1));
                sim.mover(point, shape, velocity);
            }
            sim.run(10);
            results.push(sim.points());
        }
        assert_eq!(results[0], results[1], "seed {seed}");
        assert_eq!(results[0], results[2], "seed {seed}");
    }
}

#[test]
fn a_replayed_tick_gives_the_same_result() {
    let mut sim = Sim::new();
    crowd(&mut sim, 3, 150, 30, 20.0);
    sim.run(10);
    let snapshot: Snapshot = sim.world.snapshot();
    sim.run(30);
    let first = sim.points();
    sim.world.restore(&snapshot);
    sim.run(30);
    assert_eq!(sim.points(), first);
}

/// A component that moves the entities it is added to to another archetype.
struct Marker;
impl Component for Marker {}

#[test]
fn the_order_the_bodies_are_stored_in_does_not_change_the_result() {
    let mut first = Sim::new();
    crowd(&mut first, 5, 100, 20, 15.0);
    // The same bodies, with the same entities, stored in another order.
    let mut second = Sim::new();
    crowd(&mut second, 5, 100, 20, 15.0);
    let movers: Vec<_> = second
        .world
        .query::<(Entity, &Velocity)>()
        .map(|(entity, _)| entity)
        .collect();
    for entity in movers.into_iter().step_by(2) {
        second.world.insert(entity, Marker);
    }
    first.run(60);
    second.run(60);
    assert_eq!(first.points(), second.points());
}

#[test]
fn a_sensor_finds_what_enters_stays_and_leaves() {
    let mut sim = Sim::new();
    let sensor = sim.sensor(Vec2::ZERO, Shape::circle(1.0));
    let body = sim.mover(Vec2::new(-3.0, 0.0), character(), Vec2::new(SPEED, 0.0));
    let (mut entered, mut left, mut inside_ticks) = (Vec::new(), Vec::new(), 0);
    for tick in 0..60 {
        sim.run(1);
        let sensed = sim.sensed(sensor);
        if !sensed.entered().is_empty() {
            entered.push((tick, sensed.entered().to_vec()));
        }
        if !sensed.left().is_empty() {
            left.push((tick, sensed.left().to_vec()));
        }
        if sensed.inside() == [body] {
            inside_ticks += 1;
        }
    }
    // It overlaps the sensor from x > -1.5 to x < 1.5: from tick 15 to tick 44.
    assert_eq!(entered, [(15, vec![body])]);
    assert_eq!(left, [(45, vec![body])]);
    assert_eq!(inside_ticks, 30);
    // The sensor does not stop it.
    assert!((sim.point(body).x - 3.0).abs() < 1.0e-4);
}

#[test]
fn a_sensor_finds_the_bodies_already_inside_at_the_first_step() {
    let mut sim = Sim::new();
    let sensor = sim.sensor(Vec2::ZERO, Shape::rect(Vec2::splat(4.0)));
    let a = sim.wall(Vec2::new(1.0, 1.0), Shape::rect(Vec2::ONE));
    let b = sim.wall(Vec2::new(-2.4, 0.0), Shape::circle(0.5));
    sim.wall(Vec2::new(-2.6, 0.0), Shape::circle(0.5));
    sim.run(1);
    assert_eq!(sim.sensed(sensor).entered(), [a, b]);
    assert_eq!(sim.sensed(sensor).inside(), [a, b]);
    sim.run(1);
    assert_eq!(sim.sensed(sensor).entered(), []);
    assert_eq!(sim.sensed(sensor).inside(), [a, b]);
}

#[test]
fn a_sensor_ignores_its_own_body_and_what_has_no_collider() {
    let mut sim = Sim::new();
    let character = sim.mover(Vec2::ZERO, character(), Vec2::ZERO);
    sim.world.insert(character, Sensor::new(Shape::circle(2.0)));
    sim.world.spawn(Position::new(at(Vec2::new(1.0, 0.0))));
    let coin = sim.wall(Vec2::new(0.0, 1.0), Shape::circle(0.2));
    sim.run(1);
    assert_eq!(sim.sensed(character).inside(), [coin]);
}

#[test]
fn a_sensor_reports_a_despawned_body_as_left() {
    let mut sim = Sim::new();
    let sensor = sim.sensor(Vec2::ZERO, Shape::circle(1.0));
    let body = sim.wall(Vec2::ZERO, Shape::circle(0.5));
    sim.run(1);
    sim.world.despawn(body);
    sim.run(1);
    assert_eq!(sim.sensed(sensor).left(), [body]);
    assert_eq!(sim.sensed(sensor).inside(), []);
    sim.run(1);
    assert_eq!(sim.sensed(sensor).left(), []);
}

#[test]
fn a_moving_sensor_goes_through_walls_and_finds_them() {
    let mut sim = Sim::new();
    let wall = sim.wall(Vec2::new(3.0, 0.0), wall_along_y());
    let sensor = sim.world.spawn((
        Position::new(WorldPos::ZERO),
        Velocity(Vec2::new(SPEED, 0.0)),
        Sensor::new(Shape::circle(0.5)),
    ));
    sim.run(30);
    assert_eq!(sim.sensed(sensor).inside(), [wall]);
    sim.run(30);
    assert!((sim.point(sensor).x - 6.0).abs() < 1.0e-4);
    assert_eq!(sim.sensed(sensor).inside(), []);
}

#[test]
fn a_sensor_finds_the_bodies_where_they_moved_during_the_step() {
    let mut sim = Sim::new();
    let sensor = sim.sensor(Vec2::new(30.0, 0.0), Shape::circle(1.0));
    // 30 tiles in one tick: far beyond where the index found it at the start of the step.
    let body = sim.mover(Vec2::ZERO, character(), Vec2::new(1_800.0, 0.0));
    sim.run(1);
    assert_eq!(sim.sensed(sensor).inside(), [body]);
}

#[test]
fn the_formats_write_the_shapes_the_velocity_the_gravity_and_the_sensor() {
    let collider: Collider = ron::from_str("(shape: Circle(radius: 0.5))").unwrap();
    assert_eq!(collider, Collider::new(Shape::circle(0.5)));
    let text = ron::to_string(&collider).unwrap();
    assert_eq!(ron::from_str::<Collider>(&text).unwrap(), collider);
    let collider: Collider =
        ron::from_str("(shape: Rect(half_size: (2.0, 0.5)), height: 1.5)").unwrap();
    assert_eq!(
        collider,
        Collider::new(Shape::rect(Vec2::new(4.0, 1.0))).with_height(1.5)
    );
    let text = ron::to_string(&collider).unwrap();
    assert_eq!(ron::from_str::<Collider>(&text).unwrap(), collider);
    let velocity: Velocity = ron::from_str("((1.0, -2.0))").unwrap();
    assert_eq!(velocity, Velocity(Vec2::new(1.0, -2.0)));
    let gravity: Gravity = ron::from_str("()").unwrap();
    assert_eq!(gravity, Gravity::default());
    let gravity: Gravity = ron::from_str("(speed: 3.0)").unwrap();
    assert_eq!(gravity.speed, 3.0);
    let text = ron::to_string(&gravity).unwrap();
    assert_eq!(ron::from_str::<Gravity>(&text).unwrap(), gravity);
    let sensor: Sensor = ron::from_str("(shape: Circle(radius: 2.0))").unwrap();
    assert_eq!(sensor, Sensor::new(Shape::circle(2.0)));
    let sensor: Sensor = ron::from_str("(shape: Circle(radius: 2.0), height: 0.5)").unwrap();
    assert_eq!(sensor, Sensor::new(Shape::circle(2.0)).with_height(0.5));
}

#[test]
fn a_body_falls_and_lands_on_the_floor_under_it() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(10.0), 0.0, 1.0);
    let body = sim.faller(Vec2::ZERO, 4.0, Vec2::ZERO);
    sim.run(1);
    assert!(sim.z(body) < 4.0);
    assert!(sim.gravity(body).speed < 0.0);
    assert!(!sim.gravity(body).on_ground());
    sim.run(60);
    assert_eq!(sim.z(body), 1.0);
    assert_eq!(sim.gravity(body).speed, 0.0);
    assert!(sim.gravity(body).on_ground());
    sim.run(60);
    assert_eq!(sim.z(body), 1.0);
    assert!(sim.gravity(body).on_ground());
}

#[test]
fn bodies_land_on_floors_at_their_own_heights() {
    let mut sim = Sim::new();
    sim.floor(Vec2::new(-5.0, 0.0), Vec2::splat(4.0), 0.0, 0.5);
    sim.floor(Vec2::new(5.0, 0.0), Vec2::splat(4.0), 2.0, 1.0);
    // A floor of no thickness, as the floor of a flat sprite.
    sim.floor(Vec2::new(0.0, 5.0), Vec2::splat(4.0), 1.5, 0.0);
    let low = sim.faller(Vec2::new(-5.0, 0.0), 6.0, Vec2::ZERO);
    let high = sim.faller(Vec2::new(5.0, 0.0), 6.0, Vec2::ZERO);
    let thin = sim.faller(Vec2::new(0.0, 5.0), 6.0, Vec2::ZERO);
    sim.run(120);
    assert_eq!(sim.z(low), 0.5);
    assert_eq!(sim.z(high), 3.0);
    assert_eq!(sim.z(thin), 1.5);
}

#[test]
fn a_fast_fall_does_not_go_through_a_thin_floor() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(4.0), 0.0, 0.0);
    let body = sim.faller(Vec2::ZERO, 50.0, Vec2::ZERO);
    sim.world.get_mut::<Gravity>(body).unwrap().speed = -6_000.0;
    sim.run(1);
    assert_eq!(sim.z(body), 0.0);
    assert!(sim.gravity(body).on_ground());
}

#[test]
fn a_body_jumps_and_lands_again() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(10.0), 0.0, 1.0);
    let body = sim.faller(Vec2::ZERO, 1.0, Vec2::ZERO);
    sim.run(1);
    assert!(sim.gravity(body).on_ground());
    assert!(sim.jump(body, 8.0));
    // In the air at once: no second jump before the physics lands it.
    assert!(!sim.jump(body, 8.0));
    let mut peak: f32 = 0.0;
    for _ in 0..60 {
        sim.run(1);
        peak = peak.max(sim.z(body));
    }
    // About `speed² / (2 × gravity)` above the floor.
    assert!((peak - 2.0).abs() < 0.1, "{peak}");
    assert_eq!(sim.z(body), 1.0);
}

#[test]
fn a_body_cannot_jump_in_the_air() {
    let mut sim = Sim::new();
    let body = sim.faller(Vec2::ZERO, 10.0, Vec2::ZERO);
    sim.run(5);
    assert!(!sim.jump(body, 8.0));
    assert!(sim.gravity(body).speed < 0.0);
}

#[test]
fn a_body_stops_under_a_ceiling() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(10.0), -1.0, 1.0);
    sim.floor(Vec2::ZERO, Vec2::splat(4.0), 2.5, 0.2);
    let body = sim.faller(Vec2::ZERO, 0.0, Vec2::ZERO);
    sim.run(1);
    assert!(sim.jump(body, 20.0));
    let mut peak: f32 = 0.0;
    for _ in 0..120 {
        sim.run(1);
        peak = peak.max(sim.z(body));
    }
    assert!(peak <= 2.5 - CHARACTER_HEIGHT + 1.0e-4, "{peak}");
    assert!(peak > 2.5 - CHARACTER_HEIGHT - 1.0e-4, "{peak}");
    assert_eq!(sim.z(body), 0.0);
}

#[test]
fn a_body_launched_up_each_tick_stays_under_a_ceiling() {
    for (ceiling, speed) in [(0.07, 60.0), (-0.3, 60.0), (0.07, 3.0), (2.11, 60.0)] {
        let mut sim = Sim::new();
        sim.floor(Vec2::ZERO, Vec2::splat(20.0), -4.0, 1.0);
        sim.floor(Vec2::ZERO, Vec2::splat(4.0), ceiling, 0.2);
        let body = sim.faller(Vec2::ZERO, -3.0, Vec2::ZERO);
        for _ in 0..30 {
            // A spring, as a game may set the speed itself.
            sim.world.get_mut::<Gravity>(body).unwrap().speed = speed;
            sim.run(1);
            let top = sim.z(body) + CHARACTER_HEIGHT;
            assert!(
                top <= ceiling + HEIGHT_SKIN,
                "{ceiling} {speed}: top at {top}"
            );
        }
    }
}

#[test]
fn floors_a_rounding_error_apart_do_not_stop_a_body() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(2.0), 0.0, 0.7);
    // Its top, `0.1 + 0.6`, is a rounding error above `0.7`.
    sim.floor(Vec2::new(2.0, 0.0), Vec2::splat(2.0), 0.1, 0.6);
    let body = sim.world.spawn((
        Position::new(WorldPos::new(0.0, 0.0, 0.7)),
        Collider::new(Shape::circle(0.3)).with_height(CHARACTER_HEIGHT),
        Velocity(Vec2::new(SPEED, 0.0)),
        Gravity::default(),
    ));
    sim.run(20);
    assert!((sim.point(body).x - 2.0).abs() < 1.0e-4);
    assert!((sim.z(body) - 0.7).abs() < HEIGHT_SKIN);
    assert!(sim.gravity(body).on_ground());
}

#[test]
fn a_body_caught_between_a_floor_and_a_low_ceiling_is_pushed_out_where_it_fits() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(20.0), -1.0, 1.0);
    // 1.7 tiles over the floor: too low for a character, which cannot be pushed down under it.
    sim.floor(Vec2::ZERO, Vec2::splat(4.0), 1.7, 0.2);
    // Near the edge, the shortest way out is on the ground plane.
    let near_edge = sim.faller(Vec2::new(1.5, 0.2), 0.0, Vec2::ZERO);
    // Near the middle, it is up onto the ceiling.
    let middle = sim.faller(Vec2::new(-0.3, 0.2), 0.0, Vec2::ZERO);
    sim.run(30);
    assert!(sim.point(near_edge).x > 2.5, "{}", sim.point(near_edge));
    assert_eq!(sim.z(near_edge), 0.0);
    assert_eq!(sim.point(middle), Vec2::new(-0.3, 0.2));
    assert!((sim.z(middle) - 1.9).abs() < 1.0e-5);
    assert!(sim.gravity(middle).on_ground());
}

#[test]
fn bodies_at_heights_that_do_not_overlap_do_not_collide() {
    let mut sim = Sim::new();
    // A bridge along `x`, from the height 2 to 2.2, over a floor.
    sim.floor(Vec2::ZERO, Vec2::splat(20.0), -1.0, 1.0);
    sim.floor(Vec2::ZERO, Vec2::new(20.0, 2.0), 2.0, 0.2);
    // One walks under the bridge, across it.
    let under = sim.faller(Vec2::new(0.0, -4.0), 0.0, Vec2::new(0.0, SPEED));
    // One walks on the bridge, along it.
    let over = sim.faller(Vec2::new(-4.0, 0.0), 2.2, Vec2::new(SPEED, 0.0));
    // One too tall to go under the bridge stops against it.
    let tall = sim.world.spawn((
        Position::new(WorldPos::new(4.0, -4.0, 0.0)),
        Collider::new(character()).with_height(3.0),
        Velocity(Vec2::new(0.0, SPEED)),
        Gravity::default(),
    ));
    sim.run(60);
    assert!((sim.point(under).y - 2.0).abs() < 1.0e-4);
    assert_eq!(sim.z(under), 0.0);
    assert!((sim.point(over).x - 2.0).abs() < 1.0e-4);
    assert_eq!(sim.z(over), 2.2);
    assert!(sim.point(tall).y < -1.5 && sim.point(tall).y > -1.5 - CONTACT);
    assert_eq!(sim.z(tall), 0.0);
}

#[test]
fn a_body_falls_when_it_walks_off_the_edge_of_a_floor() {
    let mut sim = Sim::new();
    // A platform from the height 0 to 1, on a ground whose top is at 0.
    sim.floor(Vec2::ZERO, Vec2::splat(20.0), -1.0, 1.0);
    sim.floor(Vec2::ZERO, Vec2::splat(4.0), 0.0, 1.0);
    let body = sim.faller(Vec2::ZERO, 1.0, Vec2::new(SPEED, 0.0));
    // Still on the platform while its shape overlaps it.
    sim.run(20);
    assert_eq!(sim.z(body), 1.0);
    sim.run(40);
    assert!((sim.point(body).x - 6.0).abs() < 1.0e-4);
    assert_eq!(sim.z(body), 0.0);
    assert!(sim.gravity(body).on_ground());
    // Walking back, it stops against the side of the platform.
    sim.world.get_mut::<Velocity>(body).unwrap().0 = Vec2::new(-SPEED, 0.0);
    sim.run(60);
    assert!((sim.point(body).x - 2.5).abs() < CONTACT);
    assert_eq!(sim.z(body), 0.0);
}

#[test]
fn a_body_jumps_onto_a_higher_floor() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(20.0), -1.0, 1.0);
    sim.floor(Vec2::new(4.0, 0.0), Vec2::splat(4.0), 0.0, 1.0);
    let body = sim.faller(Vec2::ZERO, 0.0, Vec2::new(SPEED, 0.0));
    sim.run(1);
    assert!(sim.jump(body, 9.0));
    sim.run(60);
    assert_eq!(sim.z(body), 1.0);
    assert!(sim.point(body).x > 2.5);
}

#[test]
fn a_body_that_starts_slightly_inside_a_floor_is_pushed_up_onto_it() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(10.0), 0.0, 1.0);
    let body = sim.faller(Vec2::ZERO, 0.9, Vec2::ZERO);
    sim.run(1);
    assert_eq!(sim.z(body), 1.0);
    assert!(sim.gravity(body).on_ground());
    assert_eq!(sim.point(body), Vec2::ZERO);
}

#[test]
fn an_entity_without_a_collider_falls_through_floors() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(10.0), 0.0, 1.0);
    let ghost = sim.world.spawn((
        Position::new(WorldPos::new(0.0, 0.0, 3.0)),
        Gravity::default(),
    ));
    sim.run(60);
    assert!(sim.z(ghost) < -5.0);
    assert!(!sim.gravity(ghost).on_ground());
}

#[test]
fn a_falling_body_lands_on_another() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(10.0), -1.0, 1.0);
    let crate_body = sim.world.spawn((
        Position::new(WorldPos::new(0.0, 0.0, 5.0)),
        Collider::new(Shape::rect(Vec2::ONE)).with_height(1.0),
        Gravity::default(),
    ));
    let below = sim.faller(Vec2::ZERO, 0.0, Vec2::ZERO);
    sim.run(120);
    assert_eq!(sim.z(below), 0.0);
    assert!((sim.z(crate_body) - CHARACTER_HEIGHT).abs() < 1.0e-5);
    assert!(sim.gravity(crate_body).on_ground());
}

#[test]
fn a_sensor_finds_the_bodies_at_its_heights_only() {
    let mut sim = Sim::new();
    sim.floor(Vec2::ZERO, Vec2::splat(20.0), -1.0, 1.0);
    sim.floor(Vec2::ZERO, Vec2::new(20.0, 2.0), 2.0, 0.2);
    // A pressure plate under the bridge, and an area that covers every height.
    let plate = sim.world.spawn((
        Position::new(WorldPos::ZERO),
        Sensor::new(Shape::circle(1.0)).with_height(0.1),
    ));
    let area = sim.sensor(Vec2::ZERO, Shape::circle(1.0));
    let under = sim.faller(Vec2::new(0.5, 0.0), 0.0, Vec2::ZERO);
    let over = sim.faller(Vec2::new(-0.5, 0.0), 2.2, Vec2::ZERO);
    sim.run(1);
    assert_eq!(sim.sensed(plate).inside(), [under]);
    let everything = sim.sensed(area).inside();
    assert!(everything.contains(&under) && everything.contains(&over));
}

/// Fills the world of `sim` with a ground, `platforms` random platforms of random heights,
/// bridges over them, and `movers` characters that gravity pulls down, dropped from above them,
/// walking in random directions, over a square of `half` tiles each side of the origin.
fn jumping_crowd(sim: &mut Sim, seed: u64, movers: usize, platforms: usize, half: f32) {
    let mut random = Lcg(seed);
    sim.floor(Vec2::ZERO, Vec2::splat(half * 4.0), -1.0, 1.0);
    let mut placed: Vec<(Shape, Vec2)> = Vec::new();
    while placed.len() < platforms {
        let size = Vec2::new(random.between(1.0, 4.0), random.between(1.0, 4.0));
        let point = Vec2::new(random.between(-half, half), random.between(-half, half));
        if placed
            .iter()
            .all(|&(other, other_point)| gap(Shape::rect(size), point, other, other_point) > 0.0)
        {
            placed.push((Shape::rect(size), point));
            sim.floor(point, size, 0.0, random.between(0.2, 1.5));
        }
    }
    for _ in 0..platforms / 2 {
        let point = Vec2::new(random.between(-half, half), random.between(-half, half));
        let size = Vec2::new(random.between(4.0, 12.0), random.between(1.0, 2.0));
        sim.floor(point, size, 3.6, 0.2);
    }
    while placed.len() < platforms + movers {
        let point = Vec2::new(random.between(-half, half), random.between(-half, half));
        let mut velocity = Vec2::new(random.between(-6.0, 6.0), random.between(-6.0, 6.0));
        // A few characters cross several cells in one tick.
        if (placed.len() - platforms).is_multiple_of(FAST_EVERY) {
            velocity *= FAST_FACTOR;
        }
        if placed
            .iter()
            .all(|&(other, other_point)| gap(character(), point, other, other_point) > 0.0)
        {
            placed.push((character(), point));
            sim.faller(point, random.between(4.0, 10.0), velocity);
        }
    }
}

/// Makes the characters of `sim` on the ground jump, one in a few at each tick.
fn jump_some(sim: &mut Sim, tick: usize) {
    let mut fallers: Vec<_> = sim
        .world
        .query::<(Entity, &Gravity)>()
        .map(|(entity, _)| entity)
        .collect();
    fallers.sort_unstable();
    for (index, entity) in fallers.into_iter().enumerate() {
        if (index + tick).is_multiple_of(7) {
            sim.jump(entity, 7.0);
        }
    }
}

#[test]
fn jumping_bodies_never_overlap() {
    for seed in 0..8 {
        let mut sim = Sim::new();
        jumping_crowd(&mut sim, seed, 60, 12, 10.0);
        let fallers: Vec<_> = sim
            .world
            .query::<(Entity, &Gravity)>()
            .map(|(entity, _)| entity)
            .collect();
        // The heights the characters stood at: the ground, the platforms and the bridges.
        let mut grounds = Vec::new();
        for tick in 0..120 {
            jump_some(&mut sim, tick);
            sim.run(1);
            for &entity in &fallers {
                if sim.gravity(entity).on_ground() {
                    grounds.push(sim.z(entity));
                }
            }
            let bodies = sim.bodies();
            for (i, &(a_entity, a, a_point, a_z, a_height)) in bodies.iter().enumerate() {
                for &(b_entity, b, b_point, b_z, b_height) in bodies.iter().skip(i + 1) {
                    // Static bodies, such as bridges, may overlap each other.
                    let moving = fallers.contains(&a_entity) || fallers.contains(&b_entity);
                    if !moving || !heights_overlap(a_z, a_height, b_z, b_height) {
                        continue;
                    }
                    let gap = gap(a, a_point, b, b_point);
                    assert!(
                        gap > -1.0e-4,
                        "seed {seed}, tick {tick}: bodies at {a_point} {a_z} and {b_point} {b_z} \
                         overlap by {gap}"
                    );
                }
            }
        }
        assert!(grounds.contains(&0.0), "seed {seed}");
        assert!(grounds.iter().any(|&z| z > 0.0 && z < 3.0), "seed {seed}");
        assert!(grounds.iter().any(|&z| z > 3.0), "seed {seed}");
    }
}

#[test]
fn jumps_give_the_same_result_whatever_the_cells_and_when_replayed() {
    for seed in 0..8 {
        let mut results = Vec::new();
        for cell_size in [2.0, 4.0, 10_000.0] {
            let mut sim = Sim::with_cell_size(cell_size);
            jumping_crowd(&mut sim, seed, 60, 12, 10.0);
            for tick in 0..30 {
                jump_some(&mut sim, tick);
                sim.run(1);
            }
            let snapshot: Snapshot = sim.world.snapshot();
            for tick in 30..60 {
                jump_some(&mut sim, tick);
                sim.run(1);
            }
            let first = (sim.bodies(), sim.gravities());
            sim.world.restore(&snapshot);
            for tick in 30..60 {
                jump_some(&mut sim, tick);
                sim.run(1);
            }
            assert_eq!((sim.bodies(), sim.gravities()), first, "seed {seed}");
            results.push(first);
        }
        assert_eq!(results[0], results[1], "seed {seed}");
        assert_eq!(results[0], results[2], "seed {seed}");
    }
}
