//! Tests of scopes: jobs run, borrow data, nest, and pass their panics on.

mod common;

use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use common::job_system;

const WORKER_COUNT: usize = 4;

#[test]
fn runs_every_job_before_returning() {
    let jobs = job_system(WORKER_COUNT);
    let ran = AtomicUsize::new(0);
    jobs.scope(|s| {
        for _ in 0..100 {
            s.spawn(|| {
                ran.fetch_add(1, Ordering::Relaxed);
            });
        }
    });
    assert_eq!(ran.into_inner(), 100);
}

#[test]
fn jobs_write_to_borrowed_data() {
    let jobs = job_system(WORKER_COUNT);
    let mut values = vec![1_u64; 1000];
    jobs.scope(|s| {
        for chunk in values.chunks_mut(64) {
            s.spawn(move || chunk.iter_mut().for_each(|value| *value *= 3));
        }
    });
    assert!(values.iter().all(|&value| value == 3));
}

#[test]
fn returns_the_value_of_the_body() {
    let jobs = job_system(WORKER_COUNT);
    let answer = jobs.scope(|s| {
        s.spawn(|| {});
        42
    });
    assert_eq!(answer, 42);
}

#[test]
fn returns_without_jobs() {
    let jobs = job_system(WORKER_COUNT);
    jobs.scope(|_| {});
}

#[test]
fn jobs_spawn_jobs_in_the_same_scope() {
    let jobs = job_system(WORKER_COUNT);
    let ran = AtomicUsize::new(0);
    let ran = &ran;
    jobs.scope(|s| {
        for _ in 0..10 {
            s.spawn(move || {
                for _ in 0..10 {
                    s.spawn(move || {
                        ran.fetch_add(1, Ordering::Relaxed);
                    });
                }
            });
        }
    });
    assert_eq!(ran.load(Ordering::Relaxed), 100);
}

#[test]
fn jobs_open_nested_scopes() {
    let jobs = job_system(WORKER_COUNT);
    let ran = AtomicUsize::new(0);
    jobs.scope(|outer| {
        for _ in 0..10 {
            outer.spawn(|| {
                let mut local = [0_u32; 10];
                jobs.scope(|inner| {
                    for value in &mut local {
                        inner.spawn(move || *value = 1);
                    }
                });
                // The inner scope is done: all its jobs wrote to `local`.
                assert_eq!(local, [1; 10]);
                ran.fetch_add(1, Ordering::Relaxed);
            });
        }
    });
    assert_eq!(ran.into_inner(), 10);
}

#[test]
fn runs_every_job_on_the_waiting_thread_without_workers() {
    let jobs = job_system(0);
    let caller = thread::current().id();
    let ran = AtomicUsize::new(0);
    jobs.scope(|s| {
        for _ in 0..10 {
            s.spawn(|| {
                assert_eq!(thread::current().id(), caller);
                ran.fetch_add(1, Ordering::Relaxed);
            });
        }
    });
    assert_eq!(ran.into_inner(), 10);
}

#[test]
fn several_threads_use_the_same_job_system() {
    let jobs = job_system(WORKER_COUNT);
    let ran = AtomicUsize::new(0);
    thread::scope(|threads| {
        for _ in 0..4 {
            threads.spawn(|| {
                jobs.scope(|s| {
                    for _ in 0..50 {
                        s.spawn(|| {
                            ran.fetch_add(1, Ordering::Relaxed);
                        });
                    }
                });
            });
        }
    });
    assert_eq!(ran.into_inner(), 200);
}

#[test]
fn panic_of_a_job_is_resumed_once_every_job_is_done() {
    let jobs = job_system(WORKER_COUNT);
    let ran = AtomicUsize::new(0);
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        jobs.scope(|s| {
            s.spawn(|| panic!("job failed"));
            for _ in 0..20 {
                s.spawn(|| {
                    ran.fetch_add(1, Ordering::Relaxed);
                });
            }
        });
    }));

    let payload = result.expect_err("the panic of the job reaches the caller");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"job failed"));
    assert_eq!(ran.into_inner(), 20);
}

#[test]
fn panic_of_the_body_is_resumed_once_every_job_is_done() {
    let jobs = job_system(WORKER_COUNT);
    let ran = AtomicUsize::new(0);
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        jobs.scope(|s| {
            for _ in 0..20 {
                s.spawn(|| {
                    ran.fetch_add(1, Ordering::Relaxed);
                });
            }
            panic!("body failed");
        });
    }));

    let payload = result.expect_err("the panic of the body reaches the caller");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"body failed"));
    assert_eq!(ran.into_inner(), 20);
}

#[test]
fn job_system_still_works_after_a_panic() {
    let jobs = job_system(WORKER_COUNT);
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        jobs.scope(|s| s.spawn(|| panic!("job failed")));
    }));
    assert!(result.is_err());

    let ran = AtomicUsize::new(0);
    jobs.scope(|s| {
        for _ in 0..10 {
            s.spawn(|| {
                ran.fetch_add(1, Ordering::Relaxed);
            });
        }
    });
    assert_eq!(ran.into_inner(), 10);
}

/// Set once a `PanicsOnFirstDrop` has been dropped. A static, because a panic payload is
/// `'static`, and only one test uses it.
static PAYLOAD_DROPPED: AtomicBool = AtomicBool::new(false);

/// A panic payload whose first drop panics.
struct PanicsOnFirstDrop;

impl Drop for PanicsOnFirstDrop {
    fn drop(&mut self) {
        assert!(
            PAYLOAD_DROPPED.swap(true, Ordering::SeqCst),
            "payload drop failed"
        );
    }
}

#[test]
fn panic_of_a_payload_drop_is_resumed_once_every_job_is_done() {
    // No workers: every job runs on the waiting thread, where a panic escaping a job would unwind
    // out of the scope at once.
    let jobs = job_system(0);
    let ran = AtomicUsize::new(0);
    let borrowed = [1_usize; 8];
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        jobs.scope(|s| {
            for _ in 0..2 {
                s.spawn(|| panic::panic_any(PanicsOnFirstDrop));
            }
            s.spawn(|| {
                ran.fetch_add(borrowed.iter().sum(), Ordering::Relaxed);
            });
        });
    }));

    let payload = result.expect_err("the panic of the payload drop reaches the caller");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"payload drop failed"));
    assert_eq!(ran.into_inner(), 8);
}
