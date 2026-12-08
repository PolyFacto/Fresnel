//! Determinism of the simulation (ADR 0012): the same seed and the same input commands give the same world,
//! whatever the number of workers and the frame rate.

#[path = "../examples/headless_demo/wanderers.rs"]
mod wanderers;

use std::num::NonZeroUsize;
use std::time::Duration;

use fresnel_app::App;
use fresnel_jobs::JobSystem;

/// Ticks simulated by each test: ten seconds of game at 60 Hz, past several waves, player requests and
/// departures.
const TICKS: u64 = 600;
/// Seed of the tests.
const SEED: u64 = 0x5EED;
/// Workers of the parallel runs: more than one, whatever the machine running the tests.
const PARALLEL_WORKERS: NonZeroUsize = NonZeroUsize::new(4).expect("4 is not zero");
/// Frame durations the frame-rate test cycles through: 240 Hz, 144 Hz and 30 Hz displays, and a hitch long
/// enough for the spiral-of-death clamp to drop ticks.
const FRAME_DURATIONS: [Duration; 4] = [
    Duration::from_nanos(4_166_667),
    Duration::from_nanos(6_944_444),
    Duration::from_nanos(33_333_333),
    Duration::from_millis(250),
];

fn jobs(workers: NonZeroUsize) -> JobSystem {
    JobSystem::with_worker_count(workers).expect("the OS creates the worker threads")
}

/// The fingerprint of the arena seeded with `seed` after [`TICKS`] ticks with the scripted player, on
/// `workers` workers.
fn fingerprint_after_run(seed: u64, workers: NonZeroUsize) -> u64 {
    let mut app = wanderers::app(seed);
    wanderers::run(&mut app, TICKS, &jobs(workers));
    assert!(!app.world().is_empty(), "the arena has wanderers");
    wanderers::fingerprint(app.world_mut())
}

#[test]
fn the_same_seed_gives_the_same_world_on_one_or_several_workers() {
    let one_worker = fingerprint_after_run(SEED, NonZeroUsize::MIN);
    assert_eq!(fingerprint_after_run(SEED, NonZeroUsize::MIN), one_worker);
    assert_eq!(fingerprint_after_run(SEED, PARALLEL_WORKERS), one_worker);
}

#[test]
fn another_seed_gives_another_world() {
    assert_ne!(
        fingerprint_after_run(SEED, NonZeroUsize::MIN),
        fingerprint_after_run(SEED + 1, NonZeroUsize::MIN)
    );
}

#[test]
fn the_frame_rate_does_not_change_the_world() {
    let jobs = jobs(PARALLEL_WORKERS);
    let mut framed = wanderers::app(SEED);
    let mut dropped_ticks = 0;
    for elapsed in FRAME_DURATIONS.into_iter().cycle() {
        if framed.next_tick() >= TICKS {
            break;
        }
        dropped_ticks += framed
            .frame(elapsed, &jobs)
            .expect("the arena's app holds its resources")
            .dropped_ticks;
    }
    assert!(dropped_ticks > 0, "the hitch exercises the clamp");

    let mut headless: App = wanderers::app(SEED);
    headless
        .run_ticks(framed.next_tick(), &jobs)
        .expect("the arena's app holds its resources");
    assert_eq!(
        wanderers::fingerprint(framed.world_mut()),
        wanderers::fingerprint(headless.world_mut())
    );
}
