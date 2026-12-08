//! Worker threads: run jobs, steal when out of work, help while waiting, sleep when idle.

use std::cell::Cell;
use std::ptr;
use std::sync::Arc;

use fresnel_core::{profile_count, profile_scope};

use crate::deque::{self, Steal};
use crate::job::JobRef;
use crate::latch::Latch;
use crate::registry::Registry;
use crate::sleep::Sleep;
use crate::sync::{spin_loop, yield_now};

/// Rounds an idle worker looks for work before going to sleep: waking a sleeping thread costs tens of
/// microseconds, more than most gaps between jobs.
const IDLE_ROUNDS: u32 = 64;
/// Idle rounds that only pause the CPU before the remaining ones yield the thread to the OS.
const IDLE_SPIN_ROUNDS: u32 = 32;
/// Mixes a worker's index into the seed of its victim-choosing sequence (the 64-bit golden ratio), so that
/// workers start stealing from different victims.
const RANDOM_SEED_MIX: u64 = 0x9E37_79B9_7F4A_7C15;
/// Counter of jobs run after being queued, wherever they ran: taken by a worker, or taken back inline by the
/// thread that queued them.
pub(crate) const EXECUTED_COUNTER: &str = "jobs.executed";
/// Counter of jobs taken from another worker's deque.
const STOLEN_COUNTER: &str = "jobs.stolen";
/// Shifts of the 64-bit xorshift generator (G. Marsaglia, *Xorshift RNGs*, 2003): left, right, left.
const XORSHIFT_SHIFTS: [u32; 3] = [13, 7, 17];

thread_local! {
    /// The worker running on this thread, or null on threads outside every pool.
    static CURRENT: Cell<*const WorkerThread> = const { Cell::new(ptr::null()) };
}

/// The state of one worker, on its own thread's stack.
#[derive(Debug)]
pub(crate) struct WorkerThread {
    index: usize,
    deque: deque::Worker,
    registry: Arc<Registry>,
    /// State of the xorshift sequence choosing where to start stealing.
    random_state: Cell<u64>,
}

impl WorkerThread {
    /// Body of worker thread `index`: runs jobs until the pool terminates.
    pub(crate) fn run(registry: Arc<Registry>, index: usize, deque: deque::Worker) {
        registry.sleep().register_current_thread(index);
        let worker = Self {
            index,
            deque,
            random_state: Cell::new((index as u64 + 1).wrapping_mul(RANDOM_SEED_MIX)),
            registry,
        };
        CURRENT.set(&raw const worker);
        worker.main_loop();
        CURRENT.set(ptr::null());
    }

    /// Runs jobs until the pool terminates. Each job taken here is a `jobs.busy` zone: the time a worker
    /// spends outside them is idle.
    fn main_loop(&self) {
        let terminate = self.registry.terminate_latch(self.index);
        while !terminate.is_set() {
            if let Some(job) = self.next_job(terminate) {
                profile_scope!("jobs.busy");
                self.execute(job);
            }
        }
    }

    /// Calls `f` with the worker running on the calling thread, or `None` outside the pools.
    pub(crate) fn with_current<R>(f: impl FnOnce(Option<&Self>) -> R) -> R {
        let current = CURRENT.get();
        // SAFETY: `current` is either null or set by `run`, which keeps the worker alive on this thread's stack
        // until it resets it. Jobs, the only code `f` can be called from on a worker, run inside `run`, and the
        // reference cannot outlive `f`.
        f(unsafe { current.as_ref() })
    }

    pub(crate) const fn index(&self) -> usize {
        self.index
    }

    pub(crate) fn registry(&self) -> &Registry {
        &self.registry
    }

    pub(crate) const fn registry_arc(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub(crate) fn sleep(&self) -> &Sleep {
        self.registry.sleep()
    }

    /// Queues `job` on this worker's deque, where it may be stolen, and wakes a sleeping worker to steal it.
    pub(crate) fn push(&self, job: JobRef) {
        self.deque.push(job);
        self.sleep().wake_one(self.next_random());
    }

    /// Takes back the most recent job of this worker's deque.
    pub(crate) fn pop(&self) -> Option<JobRef> {
        self.deque.pop()
    }

    /// Runs `job` on this thread.
    pub(crate) fn execute(&self, job: JobRef) {
        profile_count!(EXECUTED_COUNTER, 1);
        // SAFETY: every job reaches a worker through a queue, which hands each job to exactly one thread.
        unsafe { job.execute(self) };
    }

    /// Runs other jobs until `latch` is set: waiting never blocks a worker while work is available, so jobs
    /// may wait for other jobs without deadlocking the pool. Time spent with nothing to run is a `jobs.wait`
    /// zone, nested in the `jobs.busy` zone of the job that waits.
    pub(crate) fn wait_until(&self, latch: &Latch) {
        while !latch.is_set() {
            let job = self.find_work().or_else(|| {
                profile_scope!("jobs.wait");
                self.idle_until(latch)
            });
            if let Some(job) = job {
                self.execute(job);
            }
        }
    }

    /// A job to run, or `None` once `latch` may be set.
    fn next_job(&self, latch: &Latch) -> Option<JobRef> {
        self.find_work().or_else(|| self.idle_until(latch))
    }

    /// Spins, then sleeps, until a job is found (returned) or `latch` may be set (`None`).
    fn idle_until(&self, latch: &Latch) -> Option<JobRef> {
        for round in 0..IDLE_ROUNDS {
            if latch.is_set() {
                return None;
            }
            if let Some(job) = self.find_work() {
                return Some(job);
            }
            if round < IDLE_SPIN_ROUNDS {
                spin_loop();
            } else {
                yield_now();
            }
        }
        self.sleep()
            .sleep_unless(self.index, || {
                if latch.is_set() {
                    Some(None)
                } else {
                    self.find_work().map(Some)
                }
            })
            .flatten()
    }

    /// Takes a job from this worker's deque, else steals one from another worker, else takes one submitted
    /// from outside the pool.
    fn find_work(&self) -> Option<JobRef> {
        self.pop()
            .or_else(|| self.steal())
            .or_else(|| self.registry.pop_injected(self.next_random()))
    }

    /// Steals the oldest job of another worker, trying each once from a random start, and again while a
    /// steal lost a race (the deque may still hold jobs).
    fn steal(&self) -> Option<JobRef> {
        let stealers = self.registry.stealers();
        let worker_count = stealers.len();
        if worker_count <= 1 {
            return None;
        }
        let start = self.next_random() % worker_count;
        loop {
            let mut should_retry = false;
            for offset in 0..worker_count {
                let victim = (start + offset) % worker_count;
                if victim == self.index {
                    continue;
                }
                match stealers[victim].steal() {
                    Steal::Success(job) => {
                        profile_count!(STOLEN_COUNTER, 1);
                        return Some(job);
                    }
                    Steal::Retry => should_retry = true,
                    Steal::Empty => {}
                }
            }
            if !should_retry {
                return None;
            }
        }
    }

    /// Next value of this worker's xorshift sequence.
    fn next_random(&self) -> usize {
        let [first, second, third] = XORSHIFT_SHIFTS;
        let mut state = self.random_state.get();
        state ^= state << first;
        state ^= state >> second;
        state ^= state << third;
        self.random_state.set(state);
        // Truncated on 32-bit targets: only the low bits are used.
        state as usize
    }
}
