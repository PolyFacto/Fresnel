//! Runs a few frames with nested zones on the main thread and on a named worker thread, to check
//! that they show up in Tracy.
//!
//! Run it with `cargo run -p fresnel_profile --example zones --features tracy`, as described in
//! `docs/engine/procedures/profile.md`.

use std::thread;
use std::time::Duration;

const FRAME_COUNT: u32 = 60;
const STEPS_PER_FRAME: u32 = 3;
const STEP_DURATION: Duration = Duration::from_millis(2);
const WORK_DURATION: Duration = Duration::from_millis(5);

fn main() {
    fresnel_profile::set_thread_name("main");
    let worker = thread::spawn(run_worker);
    for _ in 0..FRAME_COUNT {
        run_frame();
        fresnel_profile::mark_frame();
    }
    worker.join().expect("the worker thread panicked");
}

fn run_frame() {
    fresnel_profile::zone!("frame");
    for _ in 0..STEPS_PER_FRAME {
        fresnel_profile::zone!("step");
        thread::sleep(STEP_DURATION);
    }
}

fn run_worker() {
    fresnel_profile::set_thread_name("worker");
    for _ in 0..FRAME_COUNT {
        fresnel_profile::zone!("work");
        thread::sleep(WORK_DURATION);
    }
}
