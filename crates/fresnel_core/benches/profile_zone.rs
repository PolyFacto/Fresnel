//! Cost of profiling zones and counters at their call sites.
//!
//! Run with and without the feature:
//!
//! ```text
//! cargo bench -p fresnel_core --bench profile_zone --features profiling
//! cargo bench -p fresnel_core --bench profile_zone
//! ```
//!
//! Without the feature, every case must cost the same as the baseline. With it, frames are collected every
//! [`CALLS_PER_FRAME`] calls, as the main loop will, so the cost includes collection. Measured with a plain
//! timing loop until the benchmark tooling is chosen (see `docs/open-questions.md`).

#![allow(
    clippy::print_stdout,
    reason = "a benchmark reports its measurements on standard output"
)]

use std::hint::black_box;
use std::time::Instant;

use fresnel_core::{profile_count, profile_scope};

/// Frames simulated per case.
const FRAMES: u32 = 10_000;
/// Calls per simulated frame: in the range of the zones a busy frame records.
const CALLS_PER_FRAME: u32 = 1_000;
/// Nanoseconds in one second.
const NANOS_PER_SECOND: f64 = 1e9;

/// Collects frames like the main loop; does nothing without the `profiling` feature.
#[derive(Default)]
struct FrameCollector {
    #[cfg(feature = "profiling")]
    frame: fresnel_core::profile::FrameProfile,
}

impl FrameCollector {
    fn end_frame(&mut self) {
        #[cfg(feature = "profiling")]
        fresnel_core::profile::collect_frame(&mut self.frame);
    }
}

/// Runs `call` [`CALLS_PER_FRAME`] times per frame over [`FRAMES`] frames and prints the average time per call.
fn measure(name: &str, mut call: impl FnMut(u32)) {
    let mut collector = FrameCollector::default();
    let start = Instant::now();
    for _ in 0..FRAMES {
        for index in 0..CALLS_PER_FRAME {
            call(black_box(index));
        }
        collector.end_frame();
    }
    let calls = f64::from(FRAMES) * f64::from(CALLS_PER_FRAME);
    let nanos_per_call = start.elapsed().as_secs_f64() * NANOS_PER_SECOND / calls;
    println!("{name:<40} {nanos_per_call:>8.3} ns/call");
}

fn main() {
    let state = if cfg!(feature = "profiling") {
        "enabled"
    } else {
        "disabled"
    };
    println!("profiling {state}");

    measure("baseline (empty loop)", |index| {
        black_box(index);
    });
    measure("profile_scope!", |index| {
        profile_scope!("bench.zone");
        black_box(index);
    });
    measure("profile_scope! with a nested zone", |index| {
        profile_scope!("bench.outer");
        {
            profile_scope!("bench.inner");
            black_box(index);
        }
    });
    measure("profile_count!", |index| {
        profile_count!("bench.counter", u64::from(index));
    });
}
