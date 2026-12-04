//! Tests of the threads that wait for a scope: once asleep, they still wake up for the jobs pushed
//! after them, so that no job stays in a queue while every thread sleeps.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use common::job_system;

/// Time to let another thread reach the step a test waits for, such as falling asleep.
const SETTLE: Duration = Duration::from_millis(100);
/// Time after which a test that has not finished is deadlocked.
const DEADLOCK: Duration = Duration::from_secs(20);

/// Runs `test` on its own thread, and fails if it does not finish before `DEADLOCK`.
fn without_deadlock(test: impl FnOnce() + Send + 'static) {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        test();
        sender
            .send(())
            .expect("the test thread waits for the result");
    });
    receiver
        .recv_timeout(DEADLOCK)
        .expect("the test finishes without a deadlock");
}

#[test]
fn waiting_thread_runs_a_job_pushed_after_it_fell_asleep() {
    without_deadlock(|| {
        let jobs = job_system(0);
        let first_pushed = AtomicBool::new(false);
        thread::scope(|threads| {
            // The first thread spawns a job, then sleeps in its scope. The second thread runs that
            // job, which spawns a second one into the first scope, then leaves: only the first
            // thread is left to run the second job, and it must wake up for it.
            threads.spawn(|| {
                jobs.scope(|s| {
                    s.spawn(move || {
                        thread::sleep(SETTLE * 3);
                        s.spawn(|| {});
                    });
                    first_pushed.store(true, Ordering::SeqCst);
                    thread::sleep(SETTLE);
                });
            });
            threads.spawn(|| {
                while !first_pushed.load(Ordering::SeqCst) {
                    thread::yield_now();
                }
                jobs.scope(|s| s.spawn(|| {}));
            });
        });
    });
}

#[test]
fn worker_waiting_in_a_nested_scope_runs_a_job_pushed_after_it_fell_asleep() {
    without_deadlock(|| {
        let jobs = job_system(1);
        let outer_spawned = AtomicBool::new(false);
        let helper_started = AtomicBool::new(false);
        let jobs = &jobs;
        thread::scope(|threads| {
            // The only worker runs a job that opens a nested scope and sleeps in it. A job of that
            // nested scope runs on another thread, which leaves before the job spawns a last one
            // into the injector: the sleeping threads must wake up for it.
            threads.spawn(|| {
                jobs.scope(|s| {
                    s.spawn(move || {
                        jobs.scope(|nested| {
                            nested.spawn(move || {
                                thread::sleep(SETTLE * 4);
                                nested.spawn(|| {});
                            });
                            thread::sleep(SETTLE * 2);
                        });
                    });
                    outer_spawned.store(true, Ordering::SeqCst);
                    thread::sleep(SETTLE / 2);
                });
            });
            threads.spawn(|| {
                while !outer_spawned.load(Ordering::SeqCst) {
                    thread::yield_now();
                }
                let helper_started = &helper_started;
                jobs.scope(|s| {
                    s.spawn(move || {
                        helper_started.store(true, Ordering::SeqCst);
                        thread::sleep(SETTLE * 2);
                    });
                    while !helper_started.load(Ordering::SeqCst) {
                        thread::yield_now();
                    }
                });
            });
        });
    });
}
