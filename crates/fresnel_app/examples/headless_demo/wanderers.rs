//! The scenario of the headless demo and of the determinism tests: wanderers roaming an arena.
//!
//! Every tick:
//!
//! | System | Reads | Writes |
//! |---|---|---|
//! | `arena.spawn` | `SimulationTime`, `InputCommands<SpawnRequest>` | `RngStream<SpawnRng>`, commands (spawn) |
//! | `arena.wander` | | `Velocity`, `RngStream<WanderRng>` |
//! | `arena.move` | `Velocity`, `SimulationTime` | `Position` |
//! | `arena.age` | | `Lifetime`, commands (despawn) |
//!
//! A wave of wanderers arrives every [`WAVE_INTERVAL_TICKS`], and the player asks for more through
//! [`SpawnRequest`] commands. Wanderers turn at random, and leave when their lifetime runs out: the world
//! spawns, moves and despawns entities every tick, from two random streams and on every worker.

use std::f32::consts::TAU;
use std::hash::{DefaultHasher, Hash, Hasher};

use fresnel_app::{App, AppSettings, InputCommands, RngStream, RngStreamName, SimulationTime};
use fresnel_ecs::{Commands, Component, Entity, Query, QueryState, Res, ResMut, World};
use fresnel_jobs::JobSystem;

/// Side of the square arena, in meters.
const ARENA_SIDE_M: f32 = 200.0;
/// Speed of a wanderer, in meters per second.
const SPEED_M_PER_S: f32 = 1.5;
/// Chance that a wanderer picks a new heading in a tick.
const TURN_CHANCE_PER_TICK: f32 = 0.02;
/// Ticks between two waves.
const WAVE_INTERVAL_TICKS: u64 = 120;
/// Wanderers per wave.
const WAVE_SIZE: u32 = 400;
/// Shortest and longest lifetime of a wanderer, in ticks.
const LIFETIME_TICKS: (u32, u32) = (300, 900);
/// Wanderers per batch of the parallel movement: a few microseconds of work each.
const MOVE_BATCH_LEN: usize = 1_024;
/// The ticks at which the scripted player asks for wanderers, and how many.
const PLAYER_REQUESTS: [(u64, u32); 3] = [(30, 250), (200, 1_000), (450, 60)];

/// Asks the simulation for wanderers: an input command.
struct SpawnRequest {
    count: u32,
}

/// Randomness of where wanderers arrive, how they head and how long they stay.
struct SpawnRng;
impl RngStreamName for SpawnRng {
    const NAME: &'static str = "arena.spawn";
}

/// Randomness of the wanderers' turns.
struct WanderRng;
impl RngStreamName for WanderRng {
    const NAME: &'static str = "arena.wander";
}

struct Position {
    x_m: f32,
    y_m: f32,
}
impl Component for Position {}

struct Velocity {
    x_m_per_s: f32,
    y_m_per_s: f32,
}
impl Component for Velocity {}

/// Ticks left before the wanderer leaves.
struct Lifetime(u32);
impl Component for Lifetime {}

/// A velocity of [`SPEED_M_PER_S`] along a random heading.
fn random_velocity(rng: &mut fresnel_core::Rng) -> Velocity {
    let heading = rng.range_f32(0.0..TAU);
    Velocity {
        x_m_per_s: heading.cos() * SPEED_M_PER_S,
        y_m_per_s: heading.sin() * SPEED_M_PER_S,
    }
}

fn spawn(
    time: Res<SimulationTime>,
    requests: Res<InputCommands<SpawnRequest>>,
    mut rng: ResMut<RngStream<SpawnRng>>,
    mut commands: Commands,
) {
    let wave = if time.tick().is_multiple_of(WAVE_INTERVAL_TICKS) {
        WAVE_SIZE
    } else {
        0
    };
    let requested: u32 = requests.current().map(|request| request.count).sum();
    let (shortest, longest) = LIFETIME_TICKS;
    for _ in 0..wave + requested {
        commands.spawn((
            Position {
                x_m: rng.range_f32(0.0..ARENA_SIDE_M),
                y_m: rng.range_f32(0.0..ARENA_SIDE_M),
            },
            random_velocity(&mut rng),
            Lifetime(shortest + rng.below(longest - shortest)),
        ));
    }
}

fn wander(mut wanderers: Query<&mut Velocity>, mut rng: ResMut<RngStream<WanderRng>>) {
    // In sequence: every wanderer draws from the one stream, in the query's order.
    for velocity in wanderers.iter_mut() {
        if rng.next_f32() < TURN_CHANCE_PER_TICK {
            *velocity = random_velocity(&mut rng);
        }
    }
}

fn move_wanderers(
    mut wanderers: Query<(&mut Position, &Velocity)>,
    time: Res<SimulationTime>,
    jobs: &JobSystem,
) {
    let step_secs = time.step_secs();
    wanderers.par_for_each_mut(jobs, MOVE_BATCH_LEN, |(position, velocity)| {
        position.x_m = (position.x_m + velocity.x_m_per_s * step_secs).rem_euclid(ARENA_SIDE_M);
        position.y_m = (position.y_m + velocity.y_m_per_s * step_secs).rem_euclid(ARENA_SIDE_M);
    });
}

fn age(mut wanderers: Query<(Entity, &mut Lifetime)>, mut commands: Commands) {
    for (entity, lifetime) in wanderers.iter_mut() {
        lifetime.0 -= 1;
        if lifetime.0 == 0 {
            commands.despawn(entity);
        }
    }
}

/// The arena's app, seeded with `seed`, without entities yet.
pub fn app(seed: u64) -> App {
    let mut app = App::new(AppSettings::new(seed));
    app.add_rng_stream::<SpawnRng>();
    app.add_rng_stream::<WanderRng>();
    app.add_input_stream::<SpawnRequest>();
    let (schedule, world) = app.simulation_mut();
    let arena = schedule.add_stage("arena.simulation");
    schedule.add_system(world, arena, "arena.spawn", spawn);
    schedule.add_system(world, arena, "arena.wander", wander);
    schedule.add_system(world, arena, "arena.move", move_wanderers);
    schedule.add_system(world, arena, "arena.age", age);
    app
}

/// Sends the scripted player's request for the next tick, if there is one: what a player would do, and what a
/// replay file would hold.
fn send_player_requests(app: &mut App) {
    let next_tick = app.next_tick();
    for (_, count) in PLAYER_REQUESTS
        .into_iter()
        .filter(|&(tick, _)| tick == next_tick)
    {
        app.send_input(SpawnRequest { count });
    }
}

/// Runs `ticks` ticks headless, with the scripted player.
///
/// # Panics
///
/// If the arena's resources were removed.
pub fn run(app: &mut App, ticks: u64, jobs: &JobSystem) {
    for _ in 0..ticks {
        send_player_requests(app);
        app.run_ticks(1, jobs)
            .expect("the arena's app holds its resources");
    }
}

/// A fingerprint of every wanderer's handle and position, sorted by handle: equal fingerprints mean, in
/// practice, equal worlds.
pub fn fingerprint(world: &mut World) -> u64 {
    let mut wanderers: Vec<_> = QueryState::<(Entity, &Position)>::new(world)
        .iter(world)
        .map(|(entity, position)| (entity, position.x_m.to_bits(), position.y_m.to_bits()))
        .collect();
    wanderers.sort_unstable_by_key(|&(entity, ..)| entity);
    let mut hasher = DefaultHasher::new();
    wanderers.hash(&mut hasher);
    hasher.finish()
}
