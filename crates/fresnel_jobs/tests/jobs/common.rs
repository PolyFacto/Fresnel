//! Helpers shared by the integration tests.
//!
//! Every test runs on pools of several sizes: a single worker checks that waiting never deadlocks, several
//! workers check the concurrent paths. Sizes are smaller under Miri, which runs code much more slowly.

use std::num::NonZeroUsize;
use std::panic::{self, AssertUnwindSafe};

use fresnel_jobs::JobSystem;

/// Pool sizes every test runs on.
const WORKER_COUNTS: [usize; 3] = [1, 2, 4];

/// `normal`, or `miri` when running under Miri.
pub(crate) const fn scaled(normal: usize, miri: usize) -> usize {
    if cfg!(miri) { miri } else { normal }
}

/// A pool of `worker_count` workers.
pub(crate) fn pool(worker_count: usize) -> JobSystem {
    let worker_count = NonZeroUsize::new(worker_count).expect("tests ask for at least one worker");
    JobSystem::with_worker_count(worker_count).expect("the test machine can create threads")
}

/// Calls `test` with a pool of each size of [`WORKER_COUNTS`].
pub(crate) fn for_each_pool(test: impl Fn(&JobSystem)) {
    for worker_count in WORKER_COUNTS {
        test(&pool(worker_count));
    }
}

/// Runs `operation`, which must panic, and returns the panic message.
pub(crate) fn panic_message(operation: impl FnOnce()) -> String {
    let payload =
        panic::catch_unwind(AssertUnwindSafe(operation)).expect_err("the operation panics");
    payload
        .downcast_ref::<&str>()
        .map(ToString::to_string)
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .expect("test panics carry a message")
}

/// Sequential Fibonacci, the reference for the recursive parallel versions.
pub(crate) fn fibonacci(n: u64) -> u64 {
    if n < 2 {
        n
    } else {
        fibonacci(n - 1) + fibonacci(n - 2)
    }
}

/// Fibonacci with both recursive calls joined: thousands of nested joins, each waiting on the other half.
pub(crate) fn parallel_fibonacci(jobs: &JobSystem, n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let (a, b) = jobs.join(
        || parallel_fibonacci(jobs, n - 1),
        || parallel_fibonacci(jobs, n - 2),
    );
    a + b
}
