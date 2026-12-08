//! The stress scene: a horde of enemies roaming an arena and chasing a hero. It is the reference workload of the simulation
//! side of the engine (`docs/performance.md`), shared by the `stress_scene` demo, the `stress_tick` benchmark,
//! the `stress_determinism` tests, and the windowed `sprite_stress` demo of `fresnel_platform`, which draws it.
//!
//! Every tick, two stages run. The first applies the orders to replace the horde ([`SpawnHorde`]): the scene
//! sends one for its first tick, the windowed demo others to change the size of the horde. The second is the
//! horde's life:
//!
//! | System | Reads | Writes |
//! |---|---|---|
//! | `hero.move` | `SimulationTime`, `Arena` | `Hero` |
//! | `spatial.bucket` | `Position` (enemies) | `EnemyGrid` |
//! | `combat.contact` | `Position`, `Hero`, `SimulationTime` | `Health` |
//! | `combat.deaths` | `Health`, `Arena` | `RngStream<SpawnRng>`, commands (despawn, spawn) |
//! | `ai.steer` | `Position`, `EnemyGrid`, `Hero`, `SimulationTime` | `Velocity`, `Wander` |
//! | `physics.move` | `Velocity`, `Arena`, `SimulationTime` | `Position` |
//!
//! The hero circles the arena. Each enemy chases the hero when close, wanders around where it spawned
//! otherwise, and keeps away from the neighbours it finds in the engine's spatial grid (`fresnel_physics`).
//! Enemies inside the hero's aura lose health, and every enemy that dies comes back at a random point of the
//! arena. The population and its density stay the same, so a tick costs about the same as the next once the
//! enemies have spread apart (after [`WARMUP_TICKS`]), and the work per enemy is the same at any size.
//!
//! Enemies stand at the engine's [`Position`], which the app tracks from one tick to the next, so that a
//! window can draw them moving smoothly between two ticks, as a game's entities would.
//!
//! No order is written: the schedule derives it from the parameters. `hero.move` and `spatial.bucket` start
//! together; `combat.contact`, then `combat.deaths`, follow the hero while `ai.steer` waits for the hero and the
//! grid; `physics.move` waits for every system that reads positions. The grid rebuild, steering, damage and
//! movement also split their own work over the workers.

use std::f32::consts::TAU;

use fresnel_app::{
    App, AppSettings, InputCommands, Position, RngStream, RngStreamName, SimulationTime,
};
use fresnel_core::Rng;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Commands, Component, Entity, Query, Res, ResMut, Resource, With, World};
use fresnel_jobs::JobSystem;
use fresnel_physics::{GroundPoint, SpatialGrid};

/// The stage of the horde's life, which is also its profiling zone.
pub const STAGE: &str = "horde.simulation";
/// The systems of the horde's life (their profiling zones), in the order they are added.
pub const SYSTEMS: [&str; 6] = [
    "hero.move",
    "spatial.bucket",
    "combat.contact",
    "combat.deaths",
    "ai.steer",
    "physics.move",
];
/// Ticks after which the enemies, spawned at random, have spread apart and the hero has gathered its first
/// chasers: five seconds of game at 60 Hz. From then on, a tick costs about the same as the next, and
/// measurements start.
pub const WARMUP_TICKS: u64 = 300;
/// Radius of the hero's aura, in meters: enemies inside it take damage.
pub const AURA_RADIUS_M: f32 = 6.0;

/// The stage applying the orders to replace the horde, before its life, and its only system.
const ORDERS_STAGE: &str = "horde.orders";
const SPAWN_SYSTEM: &str = "horde.spawn";
/// Enemies per square meter of arena: the arena grows with the horde, so its density, and the work per enemy,
/// stay the same at any size.
const ENEMIES_PER_SQUARE_M: f32 = 1.0;
/// Distance under which two enemies push each other apart, in meters.
const SEPARATION_RADIUS_M: f32 = 1.0;
/// Side of a cell of the spatial grid, in meters: the separation radius, so that the neighbours of an enemy are
/// all in its cell and the eight around it.
const CELL_SIDE_M: f32 = SEPARATION_RADIUS_M;
/// Speed of an enemy wandering, in meters per second.
const WANDER_SPEED_M_PER_S: f32 = 1.0;
/// Fastest an enemy turns while wandering, either way, in radians per second.
const WANDER_TURN_RATE_PER_S: f32 = 0.5;
/// Distance under which an enemy sees the hero and chases it, in meters.
const AGGRO_RADIUS_M: f32 = 12.0;
/// Speed at which an enemy chases the hero, in meters per second.
const CHASE_SPEED_M_PER_S: f32 = 3.0;
/// Speed a touching neighbour pushes an enemy away at, in meters per second; less as the neighbour is farther.
const SEPARATION_SPEED_M_PER_S: f32 = 4.0;
/// Fastest an enemy moves, in meters per second.
const MAX_SPEED_M_PER_S: f32 = 4.0;
/// Speed of the hero along its circle, in meters per second: faster than the enemies, which trail behind.
const HERO_SPEED_M_PER_S: f32 = 5.0;
/// Radius of the hero's circle, as a fraction of the arena's side.
const HERO_ORBIT_FRACTION: f32 = 0.3;
/// Damage per second the aura deals.
const AURA_DAMAGE_PER_S: f32 = 200.0;
/// Health of a newly spawned enemy.
const FULL_HEALTH: f32 = 100.0;
/// Enemies per batch of the steering's parallel loop: a few microseconds of work each.
const STEER_BATCH_LEN: usize = 256;
/// Enemies per batch of the light parallel loops (gathering positions, movement, damage).
const LIGHT_BATCH_LEN: usize = 4_096;

/// Randomness of where enemies appear.
struct SpawnRng;
impl RngStreamName for SpawnRng {
    const NAME: &'static str = "horde.spawn";
}

/// An order to replace the horde: every enemy goes, and `enemy_count` new ones appear at random points of an
/// arena sized for them. Seen by the next tick, which applies it before the horde's life.
#[derive(Clone, Copy)]
pub struct SpawnHorde {
    pub enemy_count: u32,
}

#[derive(Clone, Copy, Default)]
struct Velocity {
    x_m_per_s: f32,
    y_m_per_s: f32,
}
impl Component for Velocity {}

/// What makes an entity an enemy: every enemy has health, nothing else has.
struct Health(f32);
impl Component for Health {}

/// How an enemy roams while it does not see the hero: along a heading that turns at a constant rate, so that
/// it mills around where it spawned.
struct Wander {
    heading: f32,
    turn_rate_per_s: f32,
}
impl Component for Wander {}

impl Wander {
    /// A random heading and turn rate.
    fn random(rng: &mut Rng) -> Self {
        Self {
            heading: rng.range_f32(0.0..TAU),
            turn_rate_per_s: rng.range_f32(-WANDER_TURN_RATE_PER_S..WANDER_TURN_RATE_PER_S),
        }
    }
}

/// The square the horde lives in, on the ground, from `(0, 0)` to `(side_m, side_m)`.
#[derive(Clone, Copy)]
pub struct Arena {
    pub side_m: f32,
}
impl Resource for Arena {}

impl Arena {
    /// The arena holding `enemy_count` enemies at [`ENEMIES_PER_SQUARE_M`].
    fn for_enemies(enemy_count: u32) -> Self {
        Self {
            side_m: (enemy_count as f32 / ENEMIES_PER_SQUARE_M).sqrt(),
        }
    }

    /// `point`, brought back inside the arena.
    fn clamp(self, point: Vec3) -> Vec3 {
        Vec3::new(
            point.x.clamp(0.0, self.side_m),
            point.y.clamp(0.0, self.side_m),
            point.z,
        )
    }

    /// A random point of the arena.
    fn random_point(self, rng: &mut Rng) -> Vec3 {
        Vec3::new(
            rng.range_f32(0.0..self.side_m),
            rng.range_f32(0.0..self.side_m),
            0.0,
        )
    }
}

/// Where the hero stands, and stood when the tick began: a window draws it between the two.
pub struct Hero {
    pub position: Position,
}
impl Resource for Hero {}

/// The point of the ground under `point`.
fn ground(point: Vec3) -> GroundPoint {
    GroundPoint {
        x_m: point.x,
        y_m: point.y,
    }
}

/// The enemies' positions, bucketed by cell of a grid over the arena.
struct EnemyGrid {
    /// The positions, gathered from the enemies in query order before being bucketed.
    positions: Vec<GroundPoint>,
    grid: SpatialGrid,
}
impl Resource for EnemyGrid {}

impl EnemyGrid {
    /// An empty grid covering `arena`.
    fn new(arena: Arena) -> Self {
        let far_corner = GroundPoint {
            x_m: arena.side_m,
            y_m: arena.side_m,
        };
        Self {
            positions: Vec::new(),
            grid: SpatialGrid::new(GroundPoint::default(), far_corner, CELL_SIDE_M),
        }
    }

    /// The push `point` gets from its neighbours closer than [`SEPARATION_RADIUS_M`]: away from each, from 1
    /// when touching to 0 at the radius, summed (unitless).
    ///
    /// A neighbour at exactly `point` is the enemy itself and pushes nothing.
    fn separation(&self, point: Vec3) -> (f32, f32) {
        let mut push = (0.0, 0.0);
        for run in self.grid.runs_near(ground(point), SEPARATION_RADIUS_M) {
            for other in run {
                let away_x_m = point.x - other.x_m;
                let away_y_m = point.y - other.y_m;
                let distance_sq = away_x_m * away_x_m + away_y_m * away_y_m;
                if distance_sq > 0.0 && distance_sq < SEPARATION_RADIUS_M * SEPARATION_RADIUS_M {
                    let distance_m = distance_sq.sqrt();
                    let strength =
                        (SEPARATION_RADIUS_M - distance_m) / (SEPARATION_RADIUS_M * distance_m);
                    push.0 += away_x_m * strength;
                    push.1 += away_y_m * strength;
                }
            }
        }
        push
    }
}

/// The components of a new enemy at a random point of `arena`, at rest and in full health.
fn enemy(arena: Arena, rng: &mut Rng) -> (Position, Velocity, Health, Wander) {
    (
        Position::new(arena.random_point(rng)),
        Velocity::default(),
        Health(FULL_HEALTH),
        Wander::random(rng),
    )
}

/// The velocity an enemy at `point` wants before keeping away from its neighbours: toward the hero if it sees
/// it, along its wandering heading otherwise.
fn intent(point: Vec3, hero: Vec3, wander: &Wander) -> Velocity {
    let to_hero_x_m = hero.x - point.x;
    let to_hero_y_m = hero.y - point.y;
    let distance_m = to_hero_x_m.hypot(to_hero_y_m);
    if distance_m < AGGRO_RADIUS_M {
        let speed_per_m = CHASE_SPEED_M_PER_S / distance_m.max(f32::EPSILON);
        Velocity {
            x_m_per_s: to_hero_x_m * speed_per_m,
            y_m_per_s: to_hero_y_m * speed_per_m,
        }
    } else {
        Velocity {
            x_m_per_s: wander.heading.cos() * WANDER_SPEED_M_PER_S,
            y_m_per_s: wander.heading.sin() * WANDER_SPEED_M_PER_S,
        }
    }
}

/// Applies the last order of the tick, if any: despawns every enemy, then spawns the new horde in an arena
/// sized for it.
fn spawn(
    orders: Res<InputCommands<SpawnHorde>>,
    enemies: Query<Entity, With<Health>>,
    mut commands: Commands,
) {
    let Some(&SpawnHorde { enemy_count }) = orders.current().last() else {
        return;
    };
    for enemy in enemies.iter() {
        commands.despawn(enemy);
    }
    commands.add(move |world| spawn_horde(world, enemy_count));
}

/// Spawns `enemy_count` enemies at random points of the arena holding them, which replaces the previous one,
/// with its grid.
fn spawn_horde(world: &mut World, enemy_count: u32) {
    let arena = Arena::for_enemies(enemy_count);
    let mut rng = world
        .remove_resource::<RngStream<SpawnRng>>()
        .expect("the app adds the spawn stream with the scene");
    for _ in 0..enemy_count {
        world.spawn(enemy(arena, &mut rng));
    }
    world.insert_resource(rng);
    world.insert_resource(arena);
    world.insert_resource(EnemyGrid::new(arena));
}

fn move_hero(time: Res<SimulationTime>, arena: Res<Arena>, mut hero: ResMut<Hero>) {
    let radius_m = arena.side_m * HERO_ORBIT_FRACTION;
    let elapsed_secs = time.tick() as f32 * time.step_secs();
    let angle = (elapsed_secs * HERO_SPEED_M_PER_S / radius_m).rem_euclid(TAU);
    let center_m = arena.side_m * 0.5;
    // Where the hero stood when the tick began, then where it goes: what the app records for the entities'
    // positions, so that the hero is drawn moving smoothly too.
    hero.position = Position::new(hero.position.current);
    hero.position.current = Vec3::new(
        center_m + angle.cos() * radius_m,
        center_m + angle.sin() * radius_m,
        0.0,
    );
}

/// Gathers the enemies' positions (not those of other entities a window may add) and rebuilds the grid.
fn bucket(enemies: Query<&Position, With<Health>>, mut grid: ResMut<EnemyGrid>, jobs: &JobSystem) {
    let EnemyGrid { positions, grid } = &mut *grid;
    enemies.par_map_into(jobs, LIGHT_BATCH_LEN, positions, |position| {
        ground(position.current)
    });
    grid.rebuild(jobs, positions);
}

fn contact(
    mut enemies: Query<(&Position, &mut Health)>,
    hero: Res<Hero>,
    time: Res<SimulationTime>,
    jobs: &JobSystem,
) {
    let hero = hero.position.current;
    let damage = AURA_DAMAGE_PER_S * time.step_secs();
    enemies.par_for_each_mut(jobs, LIGHT_BATCH_LEN, |(position, health)| {
        let to_hero_x_m = hero.x - position.current.x;
        let to_hero_y_m = hero.y - position.current.y;
        if to_hero_x_m * to_hero_x_m + to_hero_y_m * to_hero_y_m < AURA_RADIUS_M * AURA_RADIUS_M {
            health.0 -= damage;
        }
    });
}

fn deaths(
    enemies: Query<(Entity, &Health)>,
    arena: Res<Arena>,
    mut rng: ResMut<RngStream<SpawnRng>>,
    mut commands: Commands,
) {
    for (entity, health) in enemies.iter() {
        if health.0 <= 0.0 {
            commands.despawn(entity);
            commands.spawn(enemy(*arena, &mut rng));
        }
    }
}

fn steer(
    mut enemies: Query<(&Position, &mut Velocity, &mut Wander)>,
    grid: Res<EnemyGrid>,
    hero: Res<Hero>,
    time: Res<SimulationTime>,
    jobs: &JobSystem,
) {
    let hero = hero.position.current;
    let grid = &*grid;
    let step_secs = time.step_secs();
    enemies.par_for_each_mut(jobs, STEER_BATCH_LEN, |(position, velocity, wander)| {
        wander.heading = (wander.heading + wander.turn_rate_per_s * step_secs).rem_euclid(TAU);
        let wanted = intent(position.current, hero, wander);
        let (push_x, push_y) = grid.separation(position.current);
        let x_m_per_s = wanted.x_m_per_s + push_x * SEPARATION_SPEED_M_PER_S;
        let y_m_per_s = wanted.y_m_per_s + push_y * SEPARATION_SPEED_M_PER_S;
        let slow_down = (MAX_SPEED_M_PER_S / x_m_per_s.hypot(y_m_per_s).max(f32::EPSILON)).min(1.0);
        *velocity = Velocity {
            x_m_per_s: x_m_per_s * slow_down,
            y_m_per_s: y_m_per_s * slow_down,
        };
    });
}

fn move_enemies(
    mut enemies: Query<(&mut Position, &Velocity)>,
    arena: Res<Arena>,
    time: Res<SimulationTime>,
    jobs: &JobSystem,
) {
    let arena = *arena;
    let step_secs = time.step_secs();
    enemies.par_for_each_mut(jobs, LIGHT_BATCH_LEN, |(position, velocity)| {
        let step = Vec3::new(velocity.x_m_per_s, velocity.y_m_per_s, 0.0) * step_secs;
        position.current = arena.clamp(position.current + step);
    });
}

/// The scene with `enemy_count` enemies, seeded with `seed`, before its first tick, which spawns them.
pub fn app(seed: u64, enemy_count: u32) -> App {
    let mut app = App::new(AppSettings::new(seed));
    app.add_rng_stream::<SpawnRng>();
    app.add_input_stream::<SpawnHorde>();
    app.send_input(SpawnHorde { enemy_count });
    app.world_mut().insert_resource(Hero {
        position: Position::new(Vec3::ZERO),
    });

    let (schedule, world) = app.simulation_mut();
    let orders = schedule.add_stage(ORDERS_STAGE);
    schedule.add_system(world, orders, SPAWN_SYSTEM, spawn);
    let stage = schedule.add_stage(STAGE);
    let [hero, grid, damage, death, steering, movement] = SYSTEMS;
    schedule.add_system(world, stage, hero, move_hero);
    schedule.add_system(world, stage, grid, bucket);
    schedule.add_system(world, stage, damage, contact);
    schedule.add_system(world, stage, death, deaths);
    schedule.add_system(world, stage, steering, steer);
    schedule.add_system(world, stage, movement, move_enemies);
    app
}
