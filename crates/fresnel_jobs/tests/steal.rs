//! Tests of work stealing: idle threads take the jobs queued by a busy worker.

mod common;

use std::sync::Barrier;
use std::sync::mpsc;
use std::thread;

use common::job_system;

const WORKER_COUNT: usize = 4;
/// Jobs spawned by the busy worker: fewer than the other threads, so that all can run at once.
const CHILD_COUNT: usize = 3;

#[test]
fn idle_workers_steal_the_jobs_of_a_busy_worker() {
    let jobs = job_system(WORKER_COUNT);
    // The parent and its children all wait here: the barrier opens only once every child runs
    // on another thread than the busy parent, at the same time.
    let barrier = Barrier::new(CHILD_COUNT + 1);

    let child_threads = jobs.scope(|s| {
        let (sender, receiver) = mpsc::channel();
        let (started_sender, started) = mpsc::channel();
        let barrier = &barrier;
        s.spawn(move || {
            let parent = thread::current().id();
            started_sender
                .send(())
                .expect("the body waits for the parent to start");
            for _ in 0..CHILD_COUNT {
                let sender = sender.clone();
                // Goes to the deque of the parent's worker, which stays busy below.
                s.spawn(move || {
                    let child = thread::current();
                    assert_ne!(
                        child.id(),
                        parent,
                        "a busy worker does not run its own jobs"
                    );
                    sender
                        .send(child.name().map(str::to_owned))
                        .expect("the receiver lives until the scope ends");
                    barrier.wait();
                });
            }
            barrier.wait();
        });
        // The calling thread runs jobs only once the body returns: until the parent starts, it
        // stays here, so the parent runs on a worker.
        started.recv().expect("the parent starts");
        receiver
    });

    let workers = child_threads
        .try_iter()
        .filter(|name| {
            name.as_deref()
                .is_some_and(|name| name.starts_with("worker "))
        })
        .count();
    // Three children ran at once outside the parent's worker: at most one on the calling thread.
    assert!(
        workers >= CHILD_COUNT - 1,
        "{workers} children ran on workers"
    );
}
