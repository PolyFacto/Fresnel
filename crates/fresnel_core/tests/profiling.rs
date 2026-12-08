//! End-to-end test of the profiler: nested zones, per-thread collection, counters and GPU zones.
//!
//! The profiler is process-wide and every collection drains all threads, so this binary holds a single test
//! that runs the scenarios one after the other.

#![cfg(feature = "profiling")]

use std::thread;

use fresnel_core::profile::{
    FrameProfile, GpuZone, ThreadProfile, collect_frame, record_gpu_zones,
};
use fresnel_core::{profile_count, profile_scope, profile_set};

/// Names of the worker threads spawned by the per-thread scenario.
const WORKER_NAMES: [&str; 2] = ["profiling-test-worker-a", "profiling-test-worker-b"];
/// Zones each worker records.
const ZONES_PER_WORKER: usize = 3;

fn thread_named<'a>(frame: &'a FrameProfile, label: &str) -> Option<&'a ThreadProfile> {
    frame
        .threads()
        .iter()
        .find(|profile| profile.label() == label)
}

fn current_thread_label() -> String {
    thread::current()
        .name()
        .expect("the test harness names its threads")
        .to_owned()
}

/// Names and depths of `profile`'s zones, in order.
fn zone_tree(profile: &ThreadProfile) -> Vec<(&'static str, u16)> {
    profile
        .zones()
        .iter()
        .map(|zone| (zone.name(), zone.depth()))
        .collect()
}

fn nested_zones_form_a_tree(frame: &mut FrameProfile) {
    {
        profile_scope!("frame");
        {
            profile_scope!("update");
            profile_scope!("physics");
        }
        profile_scope!("render");
    }
    collect_frame(frame);

    let main = thread_named(frame, &current_thread_label()).expect("main thread recorded zones");
    assert_eq!(
        zone_tree(main),
        [("frame", 0), ("update", 1), ("physics", 2), ("render", 1)]
    );
    let zones = main.zones();
    let (root, update, physics) = (zones[0], zones[1], zones[2]);
    assert!(update.duration_nanos() >= physics.duration_nanos());
    assert!(root.duration_nanos() >= update.duration_nanos());
    assert!(physics.start_nanos() >= update.start_nanos());
}

fn collected_zones_are_not_reported_again(frame: &mut FrameProfile) {
    collect_frame(frame);
    let main = thread_named(frame, &current_thread_label()).expect("main thread stays registered");
    assert!(main.zones().is_empty());
}

fn each_thread_reports_its_own_zones(frame: &mut FrameProfile) {
    let workers = WORKER_NAMES.map(|name| {
        thread::Builder::new()
            .name(name.to_owned())
            .spawn(|| {
                for _ in 0..ZONES_PER_WORKER {
                    profile_scope!("job");
                }
            })
            .expect("the test can spawn a thread")
    });
    // An explicit join waits for the thread to exit, thread-local destructors included: the workers' profiler
    // state is released before the next collections.
    for worker in workers {
        worker.join().expect("workers do not panic");
    }
    collect_frame(frame);

    let mut jobs_nanos = 0;
    for name in WORKER_NAMES {
        let worker = thread_named(frame, name).expect("each worker is reported");
        assert_eq!(zone_tree(worker), [("job", 0); ZONES_PER_WORKER]);
        let worker_nanos = worker
            .zones()
            .iter()
            .map(|zone| zone.duration_nanos())
            .sum();
        assert_eq!(worker.zone_nanos("job"), worker_nanos);
        jobs_nanos += worker_nanos;
    }
    assert_eq!(frame.zone_nanos("job"), jobs_nanos);
    assert_eq!(frame.zone_nanos("no such zone"), 0);
    assert!(
        thread_named(frame, &current_thread_label())
            .expect("main thread stays registered")
            .zones()
            .is_empty()
    );

    // The workers have exited and their zones were collected: they are no longer reported.
    collect_frame(frame);
    for name in WORKER_NAMES {
        assert!(thread_named(frame, name).is_none(), "{name} still reported");
    }
}

fn counters_restart_every_frame(frame: &mut FrameProfile) {
    let draw_calls_per_pass = [3, 4];
    for draw_calls in draw_calls_per_pass {
        profile_count!("test.draw_calls", draw_calls);
    }
    profile_count!("test.draw_calls", 1);
    for entities in [7, 9] {
        profile_set!("test.entities", entities);
    }
    collect_frame(frame);

    assert_eq!(frame.counter("test.draw_calls"), Some(8));
    assert_eq!(frame.counter("test.entities"), Some(9));
    assert_eq!(frame.counter("test.unused"), None);
    let names: Vec<_> = frame
        .counters()
        .iter()
        .map(|sample| sample.name())
        .collect();
    assert!(names.is_sorted(), "{names:?}");

    collect_frame(frame);
    assert_eq!(frame.counter("test.draw_calls"), Some(0));
    assert_eq!(frame.counter("test.entities"), Some(0));
}

fn gpu_zones_are_reported_by_the_next_collection_only(frame: &mut FrameProfile) {
    let zones = [
        GpuZone::new("test.gpu.first", 0, 300),
        GpuZone::new("test.gpu.second", 400, 100),
    ];
    record_gpu_zones(&zones[..1]);
    // A newer report replaces the previous one.
    record_gpu_zones(&zones);
    collect_frame(frame);
    assert_eq!(frame.gpu_zones(), zones);

    collect_frame(frame);
    assert!(frame.gpu_zones().is_empty());
}

#[test]
fn profiler_collects_nested_zones_threads_and_counters() {
    let mut frame = FrameProfile::new();
    nested_zones_form_a_tree(&mut frame);
    collected_zones_are_not_reported_again(&mut frame);
    each_thread_reports_its_own_zones(&mut frame);
    counters_restart_every_frame(&mut frame);
    gpu_zones_are_reported_by_the_next_collection_only(&mut frame);
}
