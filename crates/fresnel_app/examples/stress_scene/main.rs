//! Stress scene: the reference measurement of the simulation side of the engine (ECS, schedule, job system).
//!
//! Run with `cargo run -p fresnel_app --example stress_scene --release --features profiling`, or append
//! `-- <enemies>` to choose the size of the horde (10,000 by default).
//!
//! A horde of enemies closes in on a hero (see `horde.rs`): spatial bucketing, steering away from neighbours,
//! movement, damage, deaths and respawns, every tick. The demo lets the horde gather for [`horde::WARMUP_TICKS`],
//! then measures [`MEASURED_TICKS`] ticks, on one worker and then on every worker. For each, it prints the
//! time of a tick and of each system (from the profiling zones), and how busy the workers were. The figures
//! recorded as baselines are in `docs/performance.md`.

#![allow(
    clippy::print_stdout,
    reason = "the demo prints its report on standard output"
)]

mod horde;

use std::env;
use std::num::NonZeroUsize;

use fresnel_core::profile::{FrameProfile, collect_frame};
use fresnel_jobs::JobSystem;

/// Size of the horde when none is given.
const DEFAULT_ENEMY_COUNT: u32 = 10_000;
/// Seed of the scene: the same at every run, so that runs compare.
const SEED: u64 = 0x5EED;
/// Ticks measured: ten seconds of game at 60 Hz.
const MEASURED_TICKS: u64 = 600;
/// Zone of a whole tick (`docs/architecture/app.md`).
const TICK_ZONE: &str = "app.tick";
/// Zone in which the stage applies its commands (`docs/architecture/ecs.md`).
const COMMANDS_ZONE: &str = "ecs.commands";
/// Zone of a worker running jobs, and the part of it spent waiting (`docs/architecture/jobs.md`).
const BUSY_ZONE: &str = "jobs.busy";
const WAIT_ZONE: &str = "jobs.wait";
/// Counter of the entities despawned: the enemies killed.
const DESPAWNED_COUNTER: &str = "ecs.despawned";
/// Time budget of a tick at 60 Hz, in microseconds.
const TICK_BUDGET_MICROS: f64 = 1e6 / 60.0;
/// Nanoseconds in a microsecond, for the report.
const NANOS_PER_MICRO: f64 = 1e3;
/// Percentile reported for the slow ticks.
const SLOW_PERCENTILE: f64 = 0.99;
/// Ticks per second of game, for the kill rate.
const TICKS_PER_SEC: f64 = 60.0;

/// Durations of one zone, one sample per tick, in nanoseconds.
struct ZoneSamples {
    name: &'static str,
    nanos: Vec<u64>,
}

impl ZoneSamples {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            nanos: Vec::new(),
        }
    }

    /// Adds the total time of the zone over `frame`.
    fn record(&mut self, frame: &FrameProfile) {
        self.nanos.push(zone_total_nanos(frame, self.name));
    }

    fn mean_micros(&self) -> f64 {
        self.nanos.iter().sum::<u64>() as f64 / self.nanos.len().max(1) as f64 / NANOS_PER_MICRO
    }

    /// The duration below which a `fraction` of the samples fall, in microseconds.
    fn percentile_micros(&self, fraction: f64) -> f64 {
        let mut sorted = self.nanos.clone();
        sorted.sort_unstable();
        let index = ((sorted.len() as f64 - 1.0) * fraction).round() as usize;
        sorted.get(index).copied().unwrap_or_default() as f64 / NANOS_PER_MICRO
    }

    fn max_micros(&self) -> f64 {
        self.nanos.iter().copied().max().unwrap_or_default() as f64 / NANOS_PER_MICRO
    }
}

/// Total time of the zones named `name` over `frame`, on every thread, in nanoseconds.
fn zone_total_nanos(frame: &FrameProfile, name: &str) -> u64 {
    frame
        .threads()
        .iter()
        .flat_map(|thread| thread.zones())
        .filter(|zone| zone.name() == name)
        .map(|zone| zone.duration_nanos())
        .sum()
}

/// What one run measured.
struct Measurement {
    worker_count: usize,
    tick: ZoneSamples,
    /// The systems, then the commands.
    parts: Vec<ZoneSamples>,
    busy: ZoneSamples,
    wait: ZoneSamples,
    killed: u64,
}

/// Lets a horde of `enemy_count` gather on `jobs`, then measures [`MEASURED_TICKS`] ticks.
fn measure(enemy_count: u32, jobs: &JobSystem) -> Measurement {
    let mut app = horde::app(SEED, enemy_count);
    app.run_ticks(horde::WARMUP_TICKS, jobs)
        .expect("the scene's app holds its resources");
    let mut frame = FrameProfile::new();
    collect_frame(&mut frame);
    let mut measurement = Measurement {
        worker_count: jobs.worker_count(),
        tick: ZoneSamples::new(TICK_ZONE),
        parts: horde::SYSTEMS
            .into_iter()
            .chain([COMMANDS_ZONE])
            .map(ZoneSamples::new)
            .collect(),
        busy: ZoneSamples::new(BUSY_ZONE),
        wait: ZoneSamples::new(WAIT_ZONE),
        killed: 0,
    };
    for _ in 0..MEASURED_TICKS {
        app.run_ticks(1, jobs)
            .expect("the scene's app holds its resources");
        collect_frame(&mut frame);
        measurement.tick.record(&frame);
        for part in &mut measurement.parts {
            part.record(&frame);
        }
        measurement.busy.record(&frame);
        measurement.wait.record(&frame);
        measurement.killed += frame.counter(DESPAWNED_COUNTER).unwrap_or_default();
    }
    measurement
}

fn print_measurement(measurement: &Measurement) {
    let tick = &measurement.tick;
    let tick_mean = tick.mean_micros();
    let workers = match measurement.worker_count {
        1 => "1 worker".to_owned(),
        count => format!("{count} workers"),
    };
    println!(
        "{workers}: {tick_mean:.0} µs per tick on average, {:.0} % of the 60 Hz budget",
        tick_mean / TICK_BUDGET_MICROS * 100.0,
    );
    println!("  zone                  mean (µs)  median (µs)  p99 (µs)  max (µs)  share of tick");
    for zone in std::iter::once(tick).chain(&measurement.parts) {
        println!(
            "  {:<20} {:>10.0} {:>12.0} {:>9.0} {:>9.0} {:>13.0} %",
            zone.name,
            zone.mean_micros(),
            zone.percentile_micros(0.5),
            zone.percentile_micros(SLOW_PERCENTILE),
            zone.max_micros(),
            zone.mean_micros() / tick_mean * 100.0,
        );
    }
    let working_micros = measurement.busy.mean_micros() - measurement.wait.mean_micros();
    println!(
        "  Workers busy {:.0} % of the tick on average; {:.0} enemies killed and respawned per second.",
        working_micros / (tick_mean * measurement.worker_count as f64) * 100.0,
        measurement.killed as f64 / MEASURED_TICKS as f64 * TICKS_PER_SEC,
    );
}

fn main() {
    let enemy_count = env::args().nth(1).map_or(DEFAULT_ENEMY_COUNT, |count| {
        count
            .parse()
            .expect("the size of the horde is a whole number")
    });
    let single =
        JobSystem::with_worker_count(NonZeroUsize::MIN).expect("the OS creates a worker thread");
    let every = JobSystem::new().expect("the OS creates the worker threads");
    println!(
        "{enemy_count} enemies, {} warm-up ticks, then {MEASURED_TICKS} ticks measured:",
        horde::WARMUP_TICKS
    );
    println!();
    let one_worker = measure(enemy_count, &single);
    print_measurement(&one_worker);
    println!();
    let every_worker = measure(enemy_count, &every);
    print_measurement(&every_worker);
    println!();
    println!(
        "Every worker runs a tick {:.1}x faster than one worker.",
        one_worker.tick.mean_micros() / every_worker.tick.mean_micros()
    );
}
