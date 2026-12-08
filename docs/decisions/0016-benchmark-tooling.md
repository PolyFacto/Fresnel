# 0016 — Benchmark tooling: criterion

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
Every performance-critical system ships with benchmarks ([ADR 0007](0007-in-house-archetype-ecs.md),
[ADR 0015](0015-profiling-and-metrics.md)), and PRs that affect performance include before/after measurements.
The job system and the ECS (milestone M1) are the first systems that need them. Until now, benchmarks were plain
timing loops: one average per run, no warm-up, no confidence interval, no way to tell a real change from noise.

The harness brings nothing to the games themselves, and it never ships in them.

## Decision
Benchmarks are written with **`criterion`** (0.8), as a **dev-dependency only**, with its default features disabled
(no plotting backend, no `rayon`). It is added to the allowlist of [ADR 0003](0003-dependency-policy.md).

- Each crate keeps its benchmarks in `benches/`, one file per measured topic, declared with `harness = false`.
  The library target sets `bench = false`, so `cargo bench` only runs criterion benchmarks.
- Before/after measurements use criterion's saved baselines: measure `main` with `--save-baseline main`, then the
  branch with `--baseline main`; criterion reports the change and whether it is statistically significant.
- How to write and run them: [coding conventions](../process/coding-conventions.md#tests-and-benchmarks).

## Consequences
- Warm-up, many samples, confidence intervals, outlier detection and significance tests come for free: a
  before/after comparison on the same machine is trustworthy down to a few percent.
- About 40 extra crates are compiled for benchmarks, linting and documentation of benchmark targets (local and CI);
  none reaches a game build.
- **Regression detection in CI is not solved by this decision.** Shared CI runners vary by 10–20 % between runs,
  far above the changes we care about. CI only compiles benchmarks (through `clippy --all-targets`); running them
  automatically needs a dedicated machine or instruction counting, still an open question
  ([open-questions.md](../open-questions.md)).

## Rejected alternatives
- **In-house harness**: no dependency, but reaching criterion's statistical rigor and baseline comparison is days of
  work on a tool that gives nothing to the games; anything less keeps the noise problem of the plain timing loops.
- **`divan`**: pleasant API and allocation counting, but no saved baselines to compare against (our main need), and
  no release since 2025. Allocation-free hot loops are better guarded by tests asserting zero allocations.
