//! Headless demo: a minute of game simulated without window, GPU or audio, checked to be deterministic, then
//! the same game driven by frames of varying length.
//!
//! Run with `cargo run -p fresnel_app --example headless_demo --release`, or append `-- <seed>` to choose the
//! seed.
//!
//! The arena (see `wanderers.rs`) spawns, moves and despawns thousands of wanderers every tick, from two random
//! streams, with a scripted player sending input commands. The demo:
//!
//! 1. runs it on one worker, then on every worker, and checks that both end with the same world; then with
//!    another seed, which ends with another world;
//! 2. drives it frame by frame, as a window would, through a 240 Hz display, a 30 Hz display and a 2-second
//!    hitch, and shows how many ticks each frame runs and where the display stands between two ticks.

#![allow(
    clippy::print_stdout,
    reason = "the demo prints its report on standard output"
)]

mod wanderers;

use std::env;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

use fresnel_jobs::JobSystem;

/// Seed used when none is given.
const DEFAULT_SEED: u64 = 42;
/// Ticks of the headless runs: one minute of game at 60 Hz.
const TICKS: u64 = 3_600;
/// Milliseconds in a second, for the report.
const MILLIS_PER_SEC: f64 = 1_000.0;
/// The phases of the framed run: a name, the duration of its frames, and how many frames it lasts.
const FRAME_PHASES: [(&str, Duration, u32); 4] = [
    ("240 Hz display", Duration::from_nanos(4_166_667), 6),
    ("30 Hz display", Duration::from_nanos(33_333_333), 3),
    ("2-second hitch", Duration::from_secs(2), 1),
    ("60 Hz display", Duration::from_nanos(16_666_667), 2),
];

/// Runs the arena seeded with `seed` for [`TICKS`] ticks on `jobs`, prints a line, and returns its
/// fingerprint.
fn timed_run(label: &str, seed: u64, jobs: &JobSystem) -> u64 {
    let mut app = wanderers::app(seed);
    let start = Instant::now();
    wanderers::run(&mut app, TICKS, jobs);
    let elapsed = start.elapsed();
    let fingerprint = wanderers::fingerprint(app.world_mut());
    println!(
        "  {label:<22} {:>7.0} ms  {:>8.0} ticks/s  {:>5} wanderers  fingerprint {fingerprint:016x}",
        elapsed.as_secs_f64() * MILLIS_PER_SEC,
        TICKS as f64 / elapsed.as_secs_f64(),
        app.world().len(),
    );
    fingerprint
}

fn print_determinism(seed: u64, single: &JobSystem, every: &JobSystem) {
    println!("{TICKS} ticks headless (one minute of game at 60 Hz):");
    let reference = timed_run(&format!("seed {seed}, 1 worker"), seed, single);
    let parallel = timed_run(
        &format!("seed {seed}, {} workers", every.worker_count()),
        seed,
        every,
    );
    let other = timed_run(&format!("seed {}, 1 worker", seed + 1), seed + 1, single);
    println!(
        "  Same seed, same world: {}. Other seed, other world: {}.",
        if parallel == reference { "yes" } else { "NO" },
        if other == reference { "NO" } else { "yes" },
    );
}

fn print_frames(seed: u64, jobs: &JobSystem) {
    println!("The same game, frame by frame:");
    println!("  phase              frame (ms)  ticks  dropped  interpolation");
    let mut app = wanderers::app(seed);
    for (phase, elapsed, frames) in FRAME_PHASES {
        for _ in 0..frames {
            let steps = app
                .frame(elapsed, jobs)
                .expect("the arena's app holds its resources");
            println!(
                "  {phase:<18} {:>10.1}  {:>5}  {:>7}  {:>13.2}",
                elapsed.as_secs_f64() * MILLIS_PER_SEC,
                steps.ticks,
                steps.dropped_ticks,
                steps.interpolation,
            );
        }
    }
    println!(
        "  {} ticks run: the hitch dropped ticks instead of freezing the next frames.",
        app.next_tick()
    );
}

fn main() {
    let seed = env::args().nth(1).map_or(DEFAULT_SEED, |seed| {
        seed.parse().expect("the seed is a whole number")
    });
    let single =
        JobSystem::with_worker_count(NonZeroUsize::MIN).expect("the OS creates a worker thread");
    let every = JobSystem::new().expect("the OS creates the worker threads");
    print_determinism(seed, &single, &every);
    println!();
    print_frames(seed, &every);
}
