# Job system

> Living document. Implemented in `fresnel_jobs` ([issue #8](https://github.com/PolyFacto/Fresnel/issues/8)),
> following [ADR 0017](../decisions/0017-job-system.md).

## Goals

- Use every core: the ECS, physics, render preparation and asset loading split their work into jobs.
- Jobs borrow the data they work on: no copies, no reference counting, no allocation for the common cases.
- Jobs may wait for other jobs (a system running a parallel loop) without deadlocking the pool.
- No lock anywhere, so that no thread ever waits for another one that the OS has paused.

## Usage

The engine creates one `JobSystem` (one worker thread per logical CPU) and passes it to the systems that need it.
Every operation but `spawn` returns once all the work it started is done:

| Operation | Use | Allocation |
|---|---|---|
| `jobs.join(a, b)` | Two closures in parallel; the building block of recursive splits | None |
| `jobs.parallel_for(&items, batch_len, \|first_index, batch\| ..)` | Read-only loop over a slice, in batches | None |
| `jobs.parallel_for_mut(&mut items, batch_len, ..)` | Same, each batch borrowed mutably by one call | None |
| `jobs.parallel_for_split(items, batch_len, ..)` | Same, over any `Splittable` type: several slices cut together (the ECS's query columns) | None |
| `jobs.parallel_sort(&mut items, batch_len, &mut scratch)` | Sorts a slice: batches sorted at the same time, then merged two by two, each pass in parallel; the order of equal items depends only on the items and `batch_len`, never on the threads | None once `scratch` has grown |
| `jobs.scope(\|scope\| scope.spawn(\|scope\| ..))` | Any number of jobs borrowing local data, spawning more jobs | One per spawn |
| `jobs.run(&mut graph)` | A `TaskGraph`: tasks with dependencies, built once, run every frame | None per run |
| `jobs.run_graph(&mut graph, \|value\| ..)` | A `DependencyGraph<T>`: values visited in dependency order, by a function that borrows data for that run only (the ECS schedule's systems and their world) | None per run |
| `jobs.spawn(\|\| ..)` | A **detached** job, run in the background and waited for by nobody: it owns its data (`'static`) and reports through it, such as a channel (asset loading) | One per spawn |

```rust
let mut frame = TaskGraph::new();
let physics = frame.add(|| physics.step(&jobs), &[])?;
let animation = frame.add(|| animation.update(&jobs), &[])?;
frame.add(|| render_prep.collect(&jobs), &[physics, animation])?;
loop {
    jobs.run(&mut frame); // physics and animation in parallel, then render preparation
}
```

- **Task graph or dependency graph**: a `TaskGraph`'s tasks are closures that borrow what outlives the graph. When
  each run needs data borrowed for that run only (the world a schedule runs on), put the per-task state in a
  `DependencyGraph` and pass the shared data to `run_graph`: `TaskGraph` is a dependency graph of closures.
- **Batch size**: a batch should take at least ~10 µs. A `join` costs about 25 ns when nobody steals its second
  half, and a few hundred nanoseconds when it is stolen (see [Performance](#performance)).
- **Panics**: a panic in a job is resumed on the thread that waits for it, once every job of the operation has
  finished, so borrowed data is never left in use. A panicking graph task makes the tasks not yet started skip;
  the graph stays usable.
- **Calling from anywhere**: called from a job, an operation runs on that worker, which runs other jobs while it
  waits. Called from another thread (the main thread), it hands the work to the pool and blocks: every core runs
  a worker, so the blocked thread leaves no core unused.
- **Detached jobs** (`spawn`): for work that outlives a frame. A panic is logged (by the panic hook) and goes no
  further. Dropping the pool waits for every detached job, those they spawn included, before stopping the workers;
  never drop a pool from one of its own jobs. From a thread outside the pool, `spawn` goes through the injector:
  beyond 64 jobs waiting there, it yields until a worker takes one, so callers keep only a few in flight
  (`Assets` starts one load per two workers, [assets.md](assets.md#loading)).
- **Determinism**: the order in which jobs run, and which thread runs them, changes from run to run. Simulation
  code must produce the same result whatever the order ([coding conventions](../process/coding-conventions.md#simulation-rules-multiplayer-and-replays)):
  each job writes only its own data, and reductions combine results in a fixed order (by batch index, not by
  completion order).

## How it works

- **Workers**: `JobSystem::new` spawns one thread per logical CPU, named `fresnel-worker-N`. Each owns a
  work-stealing deque.
- **Deques** (Chase-Lev, orderings from Lê et al., PPoPP 2013): the owner pushes and pops at the bottom (LIFO: the
  job it just created, whose data is still in its cache); thieves steal at the top (FIFO: the oldest, biggest
  pieces of a recursive split). The owner synchronizes with thieves only for the last job; thieves race on one
  compare-and-swap. A full buffer is replaced by one twice as large; the old one stays alive (owned by the new
  one) until the deque is dropped, since a thief may still be reading it.
- **Injector**: threads outside the pool submit through a fixed array of 64 slots, each empty or holding one
  job; pushing and popping are one atomic operation each.
- **Jobs** are a pointer to a header (`#[repr(C)]`, first field of every job type) holding the function that runs
  it. `join` and the root job of an external call live on the waiting thread's stack (`StackJob`), graph tasks in
  the graph, scope spawns and detached jobs on the heap (`HeapJob`).
- **Finding work**: own deque, then steal from the others (starting at a random worker), then the injector.
- **Help while waiting**: a worker waiting for a latch (a `join` half, the end of a scope or a graph run) runs any
  job it finds meanwhile. A thread that waits never blocks a core that has work to do, so jobs can wait for jobs
  even on a single worker.
- **Latches**: a job's completion is an atomic flag (or a counter for scopes and graphs) set by the thread that
  finishes the work, which then wakes the waiter.
- **Sleeping**: an idle worker spins (64 rounds, the last 32 yielding to the OS), then announces itself sleeping,
  checks once more for work and for its latch, and parks its thread. Whoever publishes work or sets a latch wakes
  it. Both sides write, issue a sequentially consistent fence, then read what the other wrote, so one of them
  always sees the other: a wake-up is never lost. Parking uses `std::thread::park` (futex on Linux,
  `WaitOnAddress` on Windows), which takes no lock. New work wakes a sleeping worker chosen from a random start,
  so that all workers share the load.
- **Shutdown**: dropping the `JobSystem` waits until its detached jobs have finished (a counter of those not
  finished, which the dropping thread polls, yielding), then sets each worker's termination latch and joins the
  threads. No other work is in flight then: every other operation waits for its work.

## Profiling

With the `profiling` feature (which enables `fresnel_core`'s):

| Name | Kind | Meaning |
|---|---|---|
| `jobs.busy` | Zone, per worker | A job taken from the worker's main loop, with everything it runs while waiting |
| `jobs.wait` | Zone, nested in `jobs.busy` | Time a waiting job spent with nothing to run |
| `jobs.executed` | Counter | Queued jobs that ran (taken by a worker, or taken back by the thread that queued them) |
| `jobs.stolen` | Counter | Jobs taken from another worker's deque |

A worker's busy time over a frame is its `jobs.busy` total minus its `jobs.wait` total; the rest of the frame it
was idle. A zone is reported in the frame where it ends.

## Verification

- **Tests** (`cargo test -p fresnel_jobs`): every operation on pools of 1, 2 and 4 workers, borrowed data,
  panics, sorting (against the standard sort, every batch length, scratch reuse), graph ordering and reuse
  (task graphs and dependency graphs), external threads sharing a pool (more of them than injector slots), pools
  used from another pool's jobs, detached jobs (returning before they run, reporting through channels, spawned
  from jobs, a panicking one sparing the pool, the pool waiting for them when dropped), and stress cases (mixed frame-like workloads, 100,000 tiny jobs, deep recursion
  on a single worker).
- **Model checking** of the lock-free primitives with [`loom`](https://github.com/tokio-rs/loom), which runs a
  test under every interleaving of its threads: deque (each job taken exactly once, the last job goes to one
  thread), injector, latches, sleep protocol (no lost wake-up). The synchronization primitives they use come from
  `src/sync.rs`, which switches to loom's models under `--cfg loom`:

  ```text
  RUSTFLAGS="--cfg loom" LOOM_MAX_PREEMPTIONS=3 cargo test -p fresnel_jobs --lib --release --target-dir target/loom
  ```

  Loom explores interleavings and acquire/release visibility, but not every reordering that a sequentially
  consistent fence forbids: weakening the deque's `SeqCst` fences is not caught (checked by mutation). Those
  orderings follow the paper's, which are proven for the C11 memory model.
- **Miri** runs the unit and integration tests (with smaller sizes) and reports undefined behavior in the
  `unsafe` code: invalid pointers, data races, aliasing violations, leaks.
- Both run in CI, in the **Concurrency (Linux)** job (see [workflow.md](../process/workflow.md#continuous-integration)).

## Performance

Measured with `cargo bench -p fresnel_jobs` (release, Windows desktop, Intel Core i9-9900K: 8 cores,
16 threads, December 2026):

| Benchmark | Single thread | Job system | Speed-up |
|---|---|---|---|
| `parallel_for_mut`, heavy work (trigonometry, 100k items) | 4.10 ms | 0.52 ms | ×7.9 |
| `parallel_for_mut`, light work (3 additions, 1M items) | 2.01 ms | 1.23 ms | ×1.6 (memory bandwidth bound) |
| Recursive sum with `join`, 1M items, leaves of 4,096 | 213 µs | 37 µs | ×5.7 |

| Fixed cost | Time |
|---|---|
| `join` of empty closures, nobody steals (1 worker) | 23 ns |
| `join` of empty closures, 15 idle workers stealing every half | ~300 ns |
| `join` from a thread outside the pool (hand-over and wake-up) | 650 ns |
| Task graph run, per task (1,000 empty tasks, wide or chain) | ~220–260 ns |

The costs with idle workers are the worst case: with empty jobs, every queued job is stolen at once and handed
back across cores. Measured with workers that never sleep, they do not change: they come from contention on the
deques, not from waking threads. With real work, workers are busy and steal far less.

The demo (`cargo run -p fresnel_jobs --example jobs_demo --release --features profiling`) renders an image with
uneven rows on one thread, with `parallel_for_mut` and with a task graph, and prints each worker's load:
**×13** on the same machine (117 ms → 9 ms), every worker busy 80–97 % of the frame.

## Not covered yet

- External timeline profiler (Tracy): not for now ([ADR 0020](../decisions/0020-no-external-timeline-profiler-for-now.md));
  timelines are drawn from the engine's own profile.
- Stealing several jobs at once, and waking a sleeper only when no worker is already searching: would lower the
  cost of tiny stolen jobs; to measure against real workloads (ECS) first.
- Priorities (loads using idle workers only), pinning work to the main thread: with the systems that need them.
