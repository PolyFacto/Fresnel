# Jobs procedure

This document describes how to run work in parallel from the engine, through the `fresnel_jobs` crate (see [`overview.md`](../design/overview.md)). It covers starting the job system, spawning jobs and waiting for them, what happens when a job panics, how to see the jobs in Tracy, and how to test the crate.

## 1. Start the job system

The engine starts one job system, at its start, and passes it by reference to the code that runs work in parallel:

```rust
let jobs = fresnel_jobs::JobSystem::new(fresnel_jobs::JobConfig::default())?;
```

| Setting        | Use                                                                                                                                                      |
|----------------|----------------------------------------------------------------------------------------------------------------------------------------------------------|
| `worker_count` | Number of worker threads. By default, one per logical core but one, left to the thread that waits for the jobs. With none, every job runs on that thread |

Dropping the job system stops its workers and waits for them to exit.

## 2. Spawn jobs

Jobs are spawned in a scope. `scope` returns once every job spawned in it is done, so the jobs may borrow the data of the caller, as with [`std::thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html):

```rust
jobs.scope(|s| {
    for chunk in positions.chunks_mut(CHUNK_LEN) {
        s.spawn(move || move_chunk(chunk));
    }
});
```

- A job can spawn more jobs in the same scope, through the scope it captures: `s.spawn(move || ...)`.
- A job can open a scope of its own: the thread that waits for a scope runs other jobs meanwhile, and wakes up for new jobs while it sleeps, so nested scopes do not block the workers.
- A job is a piece of work worth a thread: a system, a chunk of entities, a pass. It is not one entity, tile or pixel: each job costs an allocation and a trip through a queue.
- A job does not block on a lock or on I/O: it would hold a worker that other jobs need.

## 3. Panics

A job that panics does not stop the others. Once every job of the scope is done, `scope` resumes the panic on the calling thread: the panic of the body of the scope if it panicked, or else the panic of the first job that panicked. The payloads of the other panics are dropped then, on the calling thread: if dropping one panics, that panic is resumed instead. The job system keeps working after it.

## 4. See the jobs in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), each worker shows up as a thread named `worker N`, each job as a `job` zone, and the time a thread waits for its scope as a `wait` zone, with the jobs it runs meanwhile nested under it. The example of the crate runs a few frames of jobs:

```
cargo run -p fresnel_jobs --example frames --features fresnel_profile/tracy
```

## 5. Test the job system

The job system holds `unsafe` code, tested under [Miri](https://github.com/rust-lang/miri) as [`rust.md`](../../../.github/conventions/rust.md) requires. After a change to the crate, run its tests under Miri too:

```
rustup toolchain install nightly --component miri,rust-src
cargo +nightly miri test -p fresnel_jobs
```

Miri runs the threads in one order, set by its seed. A concurrency bug may show up under a few orders only: after a change to how jobs run or complete, also run the tests that cover it over several seeds, for example the tests of the scopes:

```
MIRIFLAGS="-Zmiri-many-seeds=0..16" cargo +nightly miri test -p fresnel_jobs --test scope
```

In PowerShell, set the variable first: `$env:MIRIFLAGS = "-Zmiri-many-seeds=0..16"`.

The full suite over many seeds is slow, so the CI runs it every night rather than on each pull request (see [`rust.md`](../../../.github/conventions/rust.md)).
