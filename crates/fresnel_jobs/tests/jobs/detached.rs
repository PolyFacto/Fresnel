//! `JobSystem::spawn`: detached jobs, waited for by nobody.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use crate::common::{for_each_pool, pool, scaled};

#[test]
fn spawned_jobs_report_through_what_they_own() {
    let job_count = scaled(100, 8);
    for_each_pool(|jobs| {
        let (sender, receiver) = mpsc::channel();
        for index in 0..job_count {
            let sender = sender.clone();
            jobs.spawn(move || sender.send(index).expect("the receiver waits"));
        }
        let mut received: Vec<usize> = receiver.iter().take(job_count).collect();
        received.sort_unstable();
        assert_eq!(received, (0..job_count).collect::<Vec<_>>());
    });
}

#[test]
fn spawn_returns_before_the_job_runs() {
    for_each_pool(|jobs| {
        let (release, released) = mpsc::channel::<()>();
        let (done, is_done) = mpsc::channel();
        jobs.spawn(move || {
            released.recv().expect("the test releases the job");
            done.send(()).expect("the test waits");
        });
        assert!(is_done.try_recv().is_err(), "the job waits for its release");
        release.send(()).expect("the job waits");
        is_done.recv().expect("the job finishes");
    });
}

#[test]
fn dropping_the_pool_waits_for_detached_jobs() {
    let job_count = scaled(50, 6);
    for worker_count in [1, 4] {
        let count = Arc::new(AtomicUsize::new(0));
        let jobs = pool(worker_count);
        for _ in 0..job_count {
            let count = Arc::clone(&count);
            jobs.spawn(move || {
                count.fetch_add(1, Ordering::Relaxed);
            });
        }
        drop(jobs);
        assert_eq!(count.load(Ordering::Relaxed), job_count);
    }
}

#[test]
fn a_panicking_detached_job_spares_the_pool() {
    for_each_pool(|jobs| {
        jobs.spawn(|| panic!("detached job failed"));
        let (sender, receiver) = mpsc::channel();
        jobs.spawn(move || sender.send("still running").expect("the test waits"));
        assert_eq!(receiver.recv(), Ok("still running"));
        assert_eq!(jobs.join(|| 1, || 2), (1, 2));
    });
}

#[test]
fn jobs_can_spawn_detached_jobs() {
    for_each_pool(|jobs| {
        let (sender, receiver) = mpsc::channel();
        jobs.scope(|scope| {
            scope.spawn(|_| {
                jobs.spawn(move || sender.send("from a job").expect("the test waits"));
            });
        });
        assert_eq!(receiver.recv(), Ok("from a job"));
    });
}
