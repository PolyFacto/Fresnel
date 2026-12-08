//! `JobSystem::join`.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::common::{fibonacci, for_each_pool, panic_message, parallel_fibonacci, scaled};

#[test]
fn join_returns_both_results() {
    for_each_pool(|jobs| {
        assert_eq!(jobs.join(|| 1 + 1, || "two"), (2, "two"));
    });
}

#[test]
fn nested_joins_compute_the_sequential_result() {
    let n = scaled(20, 6) as u64;
    for_each_pool(|jobs| {
        assert_eq!(parallel_fibonacci(jobs, n), fibonacci(n));
    });
}

#[test]
fn join_borrows_and_mutates_local_data() {
    for_each_pool(|jobs| {
        let mut values = [1, 2, 3, 4];
        let (left, right) = values.split_at_mut(2);
        jobs.join(
            || left.iter_mut().for_each(|value| *value *= 10),
            || right.iter_mut().for_each(|value| *value *= 100),
        );
        assert_eq!(values, [10, 20, 300, 400]);
    });
}

#[test]
fn panic_in_first_closure_is_resumed_after_the_second_finishes() {
    for_each_pool(|jobs| {
        let has_second_run = AtomicBool::new(false);
        let message = panic_message(|| {
            jobs.join(
                || panic!("first failed"),
                || has_second_run.store(true, Ordering::SeqCst),
            );
        });
        assert_eq!(message, "first failed");
        assert!(has_second_run.load(Ordering::SeqCst));
    });
}

#[test]
fn panic_in_second_closure_is_resumed() {
    for_each_pool(|jobs| {
        let message = panic_message(|| {
            jobs.join(|| (), || panic!("second failed"));
        });
        assert_eq!(message, "second failed");
    });
}

#[test]
fn pool_keeps_working_after_a_panic() {
    for_each_pool(|jobs| {
        let _ = panic_message(|| {
            jobs.join(|| panic!("first failed"), || panic!("second failed"));
        });
        assert_eq!(jobs.join(|| 1, || 2), (1, 2));
    });
}
