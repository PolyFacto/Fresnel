# Rust convention

This document sets the rules for all the Rust code of the project: the toolchain and the lints, naming, comments, duplication, magic numbers, dead and deprecated code, `unsafe` and performance. Most of the code is written with an AI, so the rules are explicit and, wherever possible, enforced by a tool rather than by review. The lint and formatting configuration files of the Cargo workspace (`Cargo.toml`, `rustfmt.toml`, `clippy.toml`) enforce the rules of this document: when one of them changes, the other changes in the same pull request.

## Tooling

| Tool      | Rule                                                                                                                           |
|-----------|--------------------------------------------------------------------------------------------------------------------------------|
| Toolchain | Rust stable, pinned to one version in `rust-toolchain.toml`. Nightly features are not used                                     |
| Edition   | 2024, for every crate                                                                                                          |
| Format    | `rustfmt` with its default settings (line width 100). The useful extra options exist only on nightly                           |
| Lints     | rustc and clippy, configured once in `[workspace.lints]` of the root `Cargo.toml`. Every crate sets `[lints] workspace = true` |
| CI        | Warnings are treated as errors: a pull request with a warning does not pass                                                    |

Before pushing, run:

```
cargo fmt
cargo clippy --all-targets
cargo test
```

### Lints

| Lint or group                             | Level | Rule it enforces                               |
|-------------------------------------------|-------|------------------------------------------------|
| `clippy::all`                             | deny  | Correctness, style, complexity and performance |
| `clippy::pedantic`                        | deny  | Stricter style and documentation               |
| `missing_docs`                            | deny  | [Comments](#comments)                          |
| `unsafe_code`                             | deny  | [`unsafe`](#unsafe)                            |
| `clippy::undocumented_unsafe_blocks`      | deny  | [`unsafe`](#unsafe)                            |
| `clippy::multiple_unsafe_ops_per_block`   | deny  | [`unsafe`](#unsafe)                            |
| `clippy::dbg_macro`                       | deny  | No debug code left behind                      |
| `clippy::todo`                            | deny  | No unfinished code merged                      |
| `clippy::allow_attributes_without_reason` | deny  | Every lint exception says why                  |

`clippy::nursery` is not used: its lints are unstable and change between versions. The groups are declared with `priority = -1`, so that the single lints above override them.

The default rustc lints stay at their default level and become errors in CI, in particular the `unused` group (see [Dead code](#dead-code)), `deprecated` (see [Deprecated code](#deprecated-code)) and `unsafe_op_in_unsafe_fn` (see [`unsafe`](#unsafe)).

### Lint exceptions

A lint is turned off only locally, on the smallest item possible, and never for a whole crate. The exception uses `#[expect]` rather than `#[allow]`, because `#[expect]` warns once the exception is no longer needed. It always gives its reason:

```rust
#[expect(clippy::cast_possible_truncation, reason = "tile coordinates always fit in a u16")]
```

## Naming

### Rust naming rules

The project follows the Rust naming rules of [RFC 430](https://rust-lang.github.io/rfcs/0430-finalizing-naming-conventions.html) and of the [Rust API guidelines](https://rust-lang.github.io/api-guidelines/naming.html):

| Item                                           | Case                                       | Example                |
|------------------------------------------------|--------------------------------------------|------------------------|
| Crates, modules, functions, methods, variables | `snake_case`                               | `fresnel_ecs`, `spawn` |
| Types, traits, enum variants                   | `UpperCamelCase`                           | `JobQueue`, `Idle`     |
| Constants and statics                          | `SCREAMING_SNAKE_CASE`                     | `MAX_ENTITIES`         |
| Type parameters                                | Short `UpperCamelCase`, usually one letter | `T`, `C`               |
| Lifetimes                                      | Short lowercase                            | `'a`, `'world`         |

- Acronyms are one word: `Gpu`, `Uuid`, `gpu_buffer`, not `GPU` or `UUID`.
- Conversions follow the `as_` (free, borrowed), `to_` (costly) and `into_` (consuming) prefixes.
- Getters have no `get_` prefix: `fn position(&self)`, not `fn get_position(&self)`.
- Iterator methods are `iter`, `iter_mut` and `into_iter`.

### Project rules

| Item           | Rule                                                      | Example                               |
|----------------|-----------------------------------------------------------|---------------------------------------|
| Crates         | `fresnel_<module>`, one crate per engine module           | `fresnel_jobs`, `fresnel_render`      |
| ECS components | A plain noun, without a `Component` suffix                | `Position`, not `PositionComponent`   |
| ECS systems    | A function named after what it does, starting with a verb | `apply_gravity`, `resolve_collisions` |
| ECS resources  | A plain noun, without a `Resource` suffix                 | `Time`, `InputState`                  |

## Comments

### Doc comments

- Every public item has a `///` doc comment, and every module starts with a `//!` comment saying what it holds. `missing_docs` enforces it for crates and public items; for private modules, review does.
- A private function gets a `///` only when its role is not obvious from its name and its signature.
- A doc comment starts with a one-line summary sentence. Details follow after a blank line.
- It adds the sections that apply, which `clippy::pedantic` and `clippy::all` require:
  - `# Errors` for a function that returns a `Result`;
  - `# Panics` for a function that can panic;
  - `# Safety` for an `unsafe` function or trait (see [`unsafe`](#unsafe)).

### Line comments

- A `//` comment explains *why*, when the code cannot say it: the choice of an algorithm, a performance constraint, a workaround for a bug of a dependency.
- Every `unsafe` block has a `// SAFETY:` comment (see [`unsafe`](#unsafe)).

### Forbidden

- Commented-out code: it is deleted. Git keeps the history.
- A `TODO` without an issue number. The only accepted form is `// TODO(#12): what is left to do`.
- A comment that paraphrases the code, such as `// increment the counter` above `count += 1`.

## Duplication

- No duplicated code. Logic needed in two places is written once, in a function, a generic, or a trait. A macro is the last resort, when none of these can express it.
- Logic shared by two crates goes in a crate that both depend on, never in a copy in each.
- Two pieces of code that look the same but change for different reasons are not duplication: they stay apart.

## Magic numbers

Every meaningful value is a named constant. Its name says what the value is, and its unit when it has one:

```rust
const TILE_WIDTH_PX: u32 = 32;
const GRAVITY_TILES_PER_S2: f32 = 9.8;
```

The only literals allowed in code are:

- `0` and `1` as a neutral element or an increment;
- `2` to halve or to double;
- values in tests;
- the value that defines a constant.

No lint detects magic numbers: review checks this rule.

## Dead code

- No unused code, imports, variables or dependencies. The rustc `unused` group reports unused code, imports and variables, and fails the CI.
- An item is no more visible than it needs to be (`pub(crate)` rather than `pub`), because rustc does not report an unused `pub` item.
- A binding that a signature requires but the code does not use starts with `_`. It is not a way to keep dead code.
- rustc does not reliably report unused dependencies: when code is removed, its dependencies are removed from `Cargo.toml` in the same pull request.

## Deprecated code

- No `#[deprecated]` item. When an API changes, all its callers are updated in the same pull request, and the old version is deleted.
- No use of deprecated APIs of dependencies or of the standard library: the `deprecated` lint fails the CI. When a dependency deprecates an API, the code moves to its replacement in the pull request that updates the dependency.

## `unsafe`

### When it is allowed

`unsafe_code` is denied in the whole workspace. It is allowed only where safe Rust cannot reach the required performance or behaviour:

- the lock-free job system;
- the Structure of Arrays storage of the ECS, which the systems running in parallel share;
- FFI calls to C libraries, such as SDL3 and Steamworks;
- the creation of the wgpu surface on the window of SDL, which wgpu takes only as raw handles, since the window cannot be sent to other threads (`fresnel_render`).

Any other use needs the user's agreement first.

### How it is isolated

- The `unsafe` code lives in a dedicated module, which lifts the lint for itself only, with its reason:

  ```rust
  #[expect(unsafe_code, reason = "lock-free queue built on raw atomics")]
  mod raw;
  ```

- The module exposes a safe API: no `unsafe` crosses its boundary unless the caller can uphold a contract that the module cannot check.
- Each `unsafe` block holds one unsafe operation (`clippy::multiple_unsafe_ops_per_block`) and stays as small as possible.
- Inside an `unsafe fn`, each unsafe operation still needs its own `unsafe` block (`unsafe_op_in_unsafe_fn`, on by default in edition 2024).

### How it is documented

- Every `unsafe` block is preceded by a `// SAFETY:` comment explaining why each condition the operation requires holds (`clippy::undocumented_unsafe_blocks`):

  ```rust
  // SAFETY: `index` is below `self.len`, checked above, and the slot at `index`
  // was initialised by `push`.
  let value = unsafe { self.data.get_unchecked(index) };
  ```

- Every `unsafe fn` and `unsafe trait` has a `# Safety` section listing what the caller must guarantee (`clippy::missing_safety_doc`).

### How it is tested

The `unsafe` code is covered by tests that also run under [Miri](https://github.com/rust-lang/miri), which detects undefined behaviour. Miri is the only tool of the project that runs on nightly; the code itself still builds on stable. Miri cannot run FFI calls: tests that make them are skipped under Miri with `#[cfg_attr(miri, ignore)]`. The CI runs the tests of every crate that holds `unsafe` code under Miri: a crate that gains `unsafe` code is added to its Miri job in the same pull request. A crate whose only `unsafe` code is FFI calls, or calls that hand the native handles of a window to a library, such as the creation of the wgpu surface of `fresnel_render`, is not added: Miri cannot run them, and would have nothing to check. That job tries a single seed, which sets the order Miri runs the threads in. A concurrency bug may need another order to show up, so the workflow [`miri-seeds.yml`](../workflows/miri-seeds.yml) runs the same crates over many seeds every night, and on demand: a crate added to the Miri job is added there too.

## Performance

Fresnel is a real-time engine: the code that runs every frame is written for the hardware, following data-oriented design. A hot path is code that runs every frame, or for every entity, tile or pixel.

### Data layout

- Data is stored as Structure of Arrays in contiguous memory (`Vec`, slices), and processed in linear passes over it.
- Hot and cold data are split: the fields read every frame are kept apart from the ones read rarely, so that a cache line holds only useful data.
- Data refers to other data by index rather than by pointer or reference, so that it stays contiguous, movable and easy to snapshot.
- Types in hot data are kept small, and their fields ordered to avoid padding.

### In hot paths

- No heap allocation: buffers are allocated once, with `with_capacity`, then cleared and reused.
- No dynamic dispatch (`dyn Trait`, `Box<dyn Trait>`) per element: generics, or data grouped by type and processed in batches.
- No branch per element in tight loops: data is sorted or partitioned by kind first, so that each loop handles one kind.
- No hash map lookup per element: direct indexing into arrays.
- Iterators rather than indexing in loops, so that the compiler can remove the bounds checks.

### Measure first

An optimisation is made only after measuring it. A pull request that changes performance shows the numbers before and after, from a benchmark or a profile.
