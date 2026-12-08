//! Profiling demo: simulated frames on a main thread and two workers, printed as a zone tree with counters.
//!
//! Run with `cargo run -p fresnel_core --example profiling_demo --features profiling`.
//!
//! The workers are plain scoped threads standing in for the future job system.

#![allow(
    clippy::print_stdout,
    reason = "the demo prints its report on standard output"
)]

use std::thread;
use std::time::Duration;

use fresnel_core::profile::{FrameProfile, collect_frame};
use fresnel_core::{profile_count, profile_scope, profile_set};

/// Frames simulated and printed.
const FRAME_COUNT: u64 = 3;
/// Worker threads running jobs during each frame.
const WORKER_COUNT: usize = 2;
/// Jobs each worker runs per frame.
const JOBS_PER_WORKER: u64 = 2;
/// Simulated entities added per frame, reported through a counter.
const ENTITIES_PER_FRAME: u64 = 400;
/// Time spent by each simulated piece of work.
const WORK_DURATION: Duration = Duration::from_millis(2);
/// Nanoseconds in one millisecond.
const NANOS_PER_MILLI: f64 = 1e6;
/// Indentation per zone depth in the printed tree.
const INDENT_PER_DEPTH: usize = 2;

fn simulate_work() {
    thread::sleep(WORK_DURATION);
}

fn run_frame(frame_index: u64) {
    profile_scope!("frame");
    {
        profile_scope!("simulation");
        thread::scope(|scope| {
            for worker in 0..WORKER_COUNT {
                thread::Builder::new()
                    .name(format!("worker-{worker}"))
                    .spawn_scoped(scope, || {
                        for _ in 0..JOBS_PER_WORKER {
                            profile_scope!("job");
                            profile_count!("demo.jobs", 1);
                            simulate_work();
                        }
                    })
                    .expect("the demo can spawn its workers");
            }
        });
        profile_set!("demo.entities", (frame_index + 1) * ENTITIES_PER_FRAME);
    }
    {
        profile_scope!("render");
        {
            profile_scope!("render.sprites");
            simulate_work();
        }
        profile_count!("demo.draw_calls", 3);
    }
}

fn print_frame(frame_index: u64, frame: &FrameProfile) {
    println!("== frame {frame_index}");
    for thread in frame.threads() {
        println!("  [{}]", thread.label());
        for zone in thread.zones() {
            let indent = INDENT_PER_DEPTH * (usize::from(zone.depth()) + 2);
            let millis = zone.duration_nanos() as f64 / NANOS_PER_MILLI;
            println!("{:indent$}{:<20} {millis:>7.3} ms", "", zone.name());
        }
    }
    for sample in frame.counters() {
        println!("  {:<20} {}", sample.name(), sample.value());
    }
}

fn main() {
    let mut frame = FrameProfile::new();
    for frame_index in 0..FRAME_COUNT {
        run_frame(frame_index);
        collect_frame(&mut frame);
        print_frame(frame_index, &frame);
    }
}
