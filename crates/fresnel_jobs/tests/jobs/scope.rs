//! `JobSystem::scope` and `Scope::spawn`.

use std::sync::atomic::{AtomicUsize, Ordering};

use fresnel_jobs::Scope;

use crate::common::{for_each_pool, panic_message, scaled};

#[test]
fn spawned_jobs_write_into_borrowed_data() {
    let chunk_count = scaled(64, 8);
    for_each_pool(|jobs| {
        let mut values = vec![0_usize; chunk_count * 4];
        jobs.scope(|scope| {
            for (chunk_index, chunk) in values.chunks_mut(4).enumerate() {
                scope.spawn(move |_| chunk.fill(chunk_index));
            }
        });
        for (index, value) in values.iter().enumerate() {
            assert_eq!(*value, index / 4);
        }
    });
}

#[test]
fn scope_returns_the_body_result() {
    for_each_pool(|jobs| {
        assert_eq!(jobs.scope(|_| "done"), "done");
    });
}

/// Spawns a binary tree of jobs `depth` levels deep below the caller, counting every job.
fn spawn_tree<'scope>(scope: &Scope<'scope>, depth: u32, count: &'scope AtomicUsize) {
    count.fetch_add(1, Ordering::Relaxed);
    if depth > 0 {
        for _ in 0..2 {
            scope.spawn(move |scope| spawn_tree(scope, depth - 1, count));
        }
    }
}

#[test]
fn jobs_spawned_by_jobs_finish_before_the_scope_returns() {
    let depth = scaled(10, 4) as u32;
    for_each_pool(|jobs| {
        let count = AtomicUsize::new(0);
        jobs.scope(|scope| spawn_tree(scope, depth, &count));
        assert_eq!(count.into_inner(), (1 << (depth + 1)) - 1);
    });
}

#[test]
fn job_panic_is_resumed_after_every_job_finishes() {
    let job_count = scaled(32, 4);
    for_each_pool(|jobs| {
        let finished = AtomicUsize::new(0);
        let message = panic_message(|| {
            jobs.scope(|scope| {
                scope.spawn(|_| panic!("job failed"));
                for _ in 0..job_count {
                    scope.spawn(|_| {
                        finished.fetch_add(1, Ordering::SeqCst);
                    });
                }
            });
        });
        assert_eq!(message, "job failed");
        assert_eq!(finished.into_inner(), job_count);
    });
}

#[test]
fn body_panic_wins_over_job_panics_and_waits_for_jobs() {
    for_each_pool(|jobs| {
        let finished = AtomicUsize::new(0);
        let message = panic_message(|| {
            jobs.scope(|scope| {
                scope.spawn(|_| panic!("job failed"));
                scope.spawn(|_| {
                    finished.fetch_add(1, Ordering::SeqCst);
                });
                panic!("body failed");
            });
        });
        assert_eq!(message, "body failed");
        assert_eq!(finished.into_inner(), 1);
    });
}

#[test]
fn scope_can_be_spawned_from_a_foreign_thread() {
    for_each_pool(|jobs| {
        let count = AtomicUsize::new(0);
        jobs.scope(|scope| {
            // A scope reference sent to a thread outside the pool still spawns onto the pool.
            std::thread::scope(|threads| {
                threads.spawn(|| {
                    scope.spawn(|_| {
                        count.fetch_add(1, Ordering::SeqCst);
                    });
                });
            });
        });
        assert_eq!(count.into_inner(), 1);
    });
}
