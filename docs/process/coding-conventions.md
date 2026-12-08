# Coding conventions

Rules for all Rust code in Fresnel. They complement the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
and are enforced by `rustfmt`, `clippy` and CI wherever possible.

## Toolchain and formatting

- Stable Rust, edition 2024, version pinned in `rust-toolchain.toml`.
- `rustfmt` with default settings (no nightly-only options). Formatting is never debated: run `cargo fmt`.
- Files are UTF-8 with LF line endings (enforced by `.gitattributes`).
- Everything in English: identifiers, comments, rustdoc, messages.

## Code quality: non-negotiable rules

1. **No god objects.** A type, module or system has **one responsibility**. No "manager" that knows everything,
   no struct accumulating unrelated fields, no function doing several jobs. When something grows several reasons
   to change, split it. ECS systems stay small and focused; shared logic goes into plain functions.
   Guarding lints: `clippy::too_many_lines`, `clippy::too_many_arguments`, `clippy::cognitive_complexity`, `clippy::struct_excessive_bools`.
2. **No magic numbers.** Every meaningful literal is a **named constant** with a doc comment (unit included),
   or a **data value** (config, RON, project settings) when designers may want to tune it.
   Only self-evident literals are allowed inline (`0`, `1`, `2` in obvious arithmetic, `0.5` for a half).
3. **No duplicated code.** Before writing something, search for an existing implementation and **reuse or extend it**.
   When the same logic appears a second time, extract it into a shared function, type or crate.
   Copy-paste is never an acceptable shortcut, including in tests (use helpers and fixtures).
4. **No dead code.** No unused functions, types, imports, features or dependencies; **no commented-out code**
   (git keeps history). `dead_code` and other `unused` lints are errors through `-D warnings`.
   Code written "for later" is not merged: it comes with the task that needs it.
   `#[allow(dead_code)]` is forbidden except with a comment referencing an issue, for a very short-lived transition.

## World conventions

- **Units**: 1 world unit = 1 meter; angles in radians; time in seconds (`f32` for frame data, `f64` or integer ticks for accumulated time).
- **Coordinates**: right-handed, **Z up**, X/Y on the ground plane.
- When a unit is ambiguous, put it in the name (`radius_m`, `delay_secs`) or use a dedicated type.

## Naming

- Standard Rust casing: `snake_case` functions/modules/variables, `UpperCamelCase` types/traits, `SCREAMING_SNAKE_CASE` constants.
- Crates are named `fresnel_<area>`.
- No abbreviations except well-known ones (`ecs`, `gpu`, `id`, `ui`, `fps`).
- Boolean names read as questions or states: `is_visible`, `has_parent`, `should_reload`.
- Constructors: `new` for the main one, `with_*` for variants, `from_*` / `try_from_*` for conversions.

## Modules and visibility

- One concept per module. Use `foo.rs` + `foo/` rather than `foo/mod.rs`.
- **Private by default**: `pub(crate)` unless something is part of the crate's API. Keep the public surface small.
- Public API is re-exported from the crate root; internal module layout can change freely.
- Respect the crate dependency rules of [overview.md](../architecture/overview.md) (simulation never depends on presentation).

## Error handling

- Recoverable errors return `Result` with a **per-crate error enum** implementing `std::error::Error` and `Display`.
- **No `unwrap()` outside tests** (`clippy::unwrap_used` denied). Use `expect("why this cannot fail")` only for true invariants.
- A panic is a bug, never a control-flow mechanism. Engine runtime code must not panic on bad content
  (missing file, malformed scene, faulty script): it reports the error and falls back.
- Errors from content (assets, scenes, scripts, mods) carry enough context to be shown in the editor: file, line, entity.

## Logging

- Use the `fresnel_core` logging macros. No `println!` / `eprintln!` in engine code.
- Levels: `error` (something failed), `warn` (degraded but working), `info` (lifecycle events), `debug`/`trace` (development).
- Never log in hot loops without rate limiting: use `log_every!`.
- Details: [logging.md](../architecture/logging.md).

## Performance

- **No allocation in hot loops** (per-frame, per-entity paths): preallocate, reuse buffers, use frame arenas.
- Data-oriented layouts: contiguous arrays, structure-of-arrays where iteration demands it.
- Prefer **handles/indices** (generational) to references or `Rc` for long-lived links between objects.
  No `Rc` / `RefCell` in engine core.
- Avoid `Box<dyn Trait>` and dynamic dispatch in hot paths; prefer generics or enums.
- `#[inline]` and other micro-optimizations only with a measurement that justifies them.
- New systems come with profiling zones and counters ([ADR 0015](../decisions/0015-profiling-and-metrics.md)).

## Simulation rules (multiplayer and replays)

- Simulation code never reads wall-clock time, the window, the GPU, audio or raw input: it uses the fixed timestep and input commands.
- No dependence on `HashMap` / `HashSet` iteration order in simulation logic; use ordered containers or sort.
- Randomness comes from **seeded** engine RNG streams, never from global or OS randomness.
- Results never depend on the order in which jobs run, nor on the thread that runs them: each job writes only its
  own data, and results are combined in a fixed order (by batch or task index, not by completion order).

## Concurrency

- Parallel work goes through `fresnel_jobs` ([jobs.md](../architecture/jobs.md)). No `std::thread::spawn` outside it
  (except dedicated I/O or audio threads, documented).
- No locks in hot paths; prefer data partitioning and message passing.
- Lock-free code synchronizes through a `sync` module that switches to `loom`'s models under `--cfg loom`, and comes
  with loom tests (`#[cfg(all(test, loom))]`) covering its interleavings.

## `unsafe`

- Only where needed (ECS storage, job system, FFI, GPU buffers), in the smallest possible scope.
- Every `unsafe` block has a `// SAFETY:` comment stating the invariant (`clippy::undocumented_unsafe_blocks` denied).
- Every `unsafe fn` documents its contract in a `# Safety` rustdoc section; `unsafe_op_in_unsafe_fn` denied.
- Crates that use `unsafe` have tests exercising those paths; Miri runs on them in CI when possible.
- Crates without a need for `unsafe` declare `#![forbid(unsafe_code)]`.

## Documentation

- Every public item has rustdoc: what it does, and `# Errors`, `# Panics`, `# Safety` sections when relevant.
- Each crate and important module starts with a module-level doc explaining its role.
- Comments explain **why**, not what. Code that needs a comment to explain *what* it does should be rewritten.
- `TODO` comments reference an issue: `// TODO(#42): handle resize while minimized`.

## Tests and benchmarks

- Unit tests next to the code in `#[cfg(test)] mod tests`; integration tests in `tests/`.
- Test names describe behavior: `despawned_entity_handle_is_invalid`.
- Every bug fix comes with a test that reproduces the bug.
- Tests are deterministic: no reliance on timing, thread scheduling or OS randomness.

### Benchmarks

Performance-critical systems have benchmarks, written with `criterion` ([ADR 0016](../decisions/0016-benchmark-tooling.md)).

- One file per measured topic in the crate's `benches/`, declared in its `Cargo.toml` with `harness = false`.
  The crate's `[lib]` sets `bench = false`, and the crate lists `criterion.workspace = true` in `[dev-dependencies]`.
- Each file opens with a doc comment saying what it measures and the exact command to run it.
- Use `std::hint::black_box` on inputs and results so the optimizer cannot remove the measured work. Include a
  baseline case (an empty iteration) when the claim is "costs nothing".
- Benchmark names are stable: criterion keeps history under them, so renaming one loses its comparisons.
  Configurations that change the result (such as a feature) get different group names.
- Run: `cargo bench -p <crate>` (all of a crate), `cargo bench -p <crate> --bench <file>` (one file), and append
  `-- <text>` to keep only benchmarks whose name contains `<text>`.
- **Before/after** for a PR that affects performance, on the same machine, nothing else running:

  ```text
  git switch main         && cargo bench -p <crate> -- --save-baseline main
  git switch <branch>     && cargo bench -p <crate> -- --baseline main
  ```

  The PR quotes the `change:` lines criterion prints for the affected benchmarks.
- Figures quoted in `docs/` state the command, the machine and the date.
- CI compiles benchmarks but does not run them: shared runners are too noisy for wall-clock measurements.

## Dependencies

- Only crates on the allowlist ([ADR 0003](../decisions/0003-dependency-policy.md)).
- Declared once in the root `[workspace.dependencies]`, then referenced with `workspace = true`.
- `Cargo.lock` is committed.

## Features and configurations

- Cargo features use short, explicit names: `dev` (development-only tools: overlay, `gilrs`…), `profiling`, `steam`.
- Release builds contain no development tooling unless explicitly enabled.
