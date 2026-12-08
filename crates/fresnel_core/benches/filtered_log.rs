//! Cost of a log call that is filtered out, the case every call site pays.
//!
//! Run with `cargo bench -p fresnel_core --bench filtered_log`. Measured with a plain timing loop until the
//! benchmark tooling is chosen (see `docs/open-questions.md`).

#![allow(
    clippy::print_stdout,
    reason = "a benchmark reports its measurements on standard output"
)]

use std::hint::black_box;
use std::time::Instant;

use fresnel_core::log::{Filter, LevelFilter, LogConfig};

/// Calls measured per case: enough for the loop to last well above the timer resolution.
const ITERATIONS: u32 = 100_000_000;
/// Nanoseconds in one second.
const NANOS_PER_SECOND: f64 = 1e9;

/// Runs `call` [`ITERATIONS`] times and prints the average time per call.
fn measure(name: &str, mut call: impl FnMut(u32)) {
    let start = Instant::now();
    for iteration in 0..ITERATIONS {
        call(black_box(iteration));
    }
    let nanos_per_call = start.elapsed().as_secs_f64() * NANOS_PER_SECOND / f64::from(ITERATIONS);
    println!("{name:<45} {nanos_per_call:>8.3} ns/call");
}

fn main() {
    fresnel_core::log::init(LogConfig {
        filter: Filter::new(LevelFilter::Warn),
        ..LogConfig::default()
    })
    .expect("a logger without file output cannot fail to initialize");

    measure("baseline (empty loop)", |iteration| {
        black_box(iteration);
    });
    measure("info! filtered out at runtime", |iteration| {
        fresnel_core::info!("value {iteration}");
    });
    measure("debug! (compiled out of release builds)", |iteration| {
        fresnel_core::debug!("value {iteration}");
    });
}
