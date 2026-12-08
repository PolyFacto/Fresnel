//! Profiling zones and counters of the workers (`profiling` feature).

use fresnel_core::profile::{FrameProfile, collect_frame};

use crate::common::pool;

#[test]
fn workers_report_busy_zones_and_job_counters() {
    let jobs = pool(2);
    let items = vec![1_u64; 4_096];
    jobs.parallel_for(&items, 64, |_, batch| {
        std::hint::black_box(batch.iter().sum::<u64>());
    });
    // A worker closes a job's zone just after the job signals its end: stopping the workers makes sure every
    // zone is recorded before the collection.
    drop(jobs);
    let mut frame = FrameProfile::new();
    collect_frame(&mut frame);

    let busy_worker = frame.threads().iter().find(|thread| {
        thread.label().starts_with("fresnel-worker-")
            && thread.zones().iter().any(|zone| zone.name() == "jobs.busy")
    });
    assert!(
        busy_worker.is_some(),
        "a worker ran the loop inside a busy zone"
    );

    let executed = frame
        .counters()
        .iter()
        .find(|sample| sample.name() == "jobs.executed")
        .map(|sample| sample.value());
    // 4,096 items in batches of 64 make 63 joins, so at least 63 queued jobs run.
    assert!(
        executed.is_some_and(|count| count >= 63),
        "executed: {executed:?}"
    );
}
