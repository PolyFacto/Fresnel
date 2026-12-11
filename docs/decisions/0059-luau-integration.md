# 0059 — Luau integration: one sandboxed VM per app, a watchdog for endless loops, scripts as assets

- **Status**: Accepted; one VM per app and the provisional script shape superseded by [0060](0060-script-api.md)
- **Date**: 2026-12-11

## Context
[ADR 0009](0009-luau-scripting.md) chose Luau, embedded through `mlua`, for gameplay scripts reloaded while the game
runs. [Issue #112](https://github.com/PolyFacto/Fresnel/issues/112) puts it in the engine: scripts read from the
game's content (mods can override them), sandboxed, deterministic in the simulation, reported with their path and
line when they fail, stopped when they loop forever, and reloaded while the game runs. The API giving scripts the
entities and the engine is the next issue ([#113](https://github.com/PolyFacto/Fresnel/issues/113)); this one had to
decide how scripts load, run, fail and reload.

Measured before deciding (Intel Core i9-9900K, December 2026): the Luau VM adds about 70 s to a clean build (its
C++ sources, compiled once, then cached) and about 1.5 MB to an executable. Luau's interrupt, which the VM calls at
every loop iteration and function call once installed, triples the cost of a loop through `mlua`: 33 ns per
iteration instead of 10.

## Decision
- **`fresnel_script`**, on top of `fresnel_app` and `fresnel_assets`, never of a presentation crate: a headless
  server runs scripts. `mlua` 0.12 with its `luau` and `send` features: `send` makes the VM `Send + Sync`, which
  resources must be, for a lock taken once per call, never contended.
- **One VM per app** (the `Scripts` resource), every script in it with **globals of its own**: a table reading
  Luau's when it lacks a name. `lua.sandbox(true)` makes the built-in libraries and globals read-only, so no
  script changes what another sees.
- **Sandbox**: Luau's pure libraries only (`math`, `string`, `table`, `buffer`, `vector`, `bit32`, `utf8`,
  `coroutine`); no `os` (clock and date), no `debug`, no `loadstring`, `getfenv` or `setfenv`. `print` writes to
  the engine's log with the script's path and line. A 64 MiB memory limit for all the scripts of a game.
- **Determinism**: `math.random` is seeded from the app's seed, through the random stream `script.random`, and
  `math.randomseed` is removed. Luau's other sources of variation (iterating tables keyed by tables or functions,
  `tostring` of a table) and the math functions' precision across platforms are left to the script API (#113).
- **Endless loops: a watchdog thread, not an instruction count.** A thread of the `Scripts` resource wakes every
  50 ms; a call into a script running for more than 250 ms is interrupted at its next loop iteration or function
  call, with an error at that line. The interrupt is armed only then (`mlua`'s one-shot interrupt), so correct
  scripts pay nothing. It re-arms itself while the call is still overdue, so a script catching errors with `pcall`
  is stopped too.
- **Scripts are assets** (`Assets<Script>`): a file is compiled to bytecode in the background when it loads, a
  syntax error fails the load with its line, and a failed reload keeps the previous version
  ([ADR 0035](0035-hot-reload.md)). Script files load and reload in the simulation's own stage, at each tick, so a
  headless app loads them too.
- **`require` is Luau's require-by-string** (`require("./format")`, `../`), resolved by names from the requiring
  file's path, through `mlua`'s `Require` trait. A module not loaded yet makes the script wait: the module is asked
  for, and the script's file runs again at the next tick, until every module it requires is loaded. Modules are
  cached by path and a generation, which changes whenever a module reloads. No aliases, `.luaurc` files or
  `init.luau` directory modules.
- **A script is a file returning a table of functions** (provisional until #113): `start(state)`, once, before the
  first tick; `tick(state)` at each tick. `state` is the script's own table, kept across ticks and reloads.
- **Failures**: an error in `start` or `tick`, or a call stopped by the watchdog, stops the script with one error
  in the log, its traceback included, until its file or a module it requires changes; the other scripts run on.
  A file that fails to run again keeps its previous functions running.
- **Hot reload**: a reloaded script runs its file again; its `state` stays, and `start` does not run again. A
  reloaded module makes every script run its file again (modules are rare, and this is right by construction).
  Locals of a script's file start over.

## Consequences
- A broken or looping script never stops the game: it is reported with its line, and runs again once saved.
- An endless loop costs a hitch of a quarter of a second, during which ticks are dropped. When a call is stopped
  depends on the machine's speed: only scripts already broken reach the limit, so correct ones stay deterministic,
  but a replay of a session in which a script was stopped may differ.
- Calling a script costs about 150 ns per script and tick (`cargo bench -p fresnel_script --bench script_call`,
  i9-9900K); Luau loops run at full speed, about 11 ns per iteration of a sum.
- Scripts start once their files and modules are loaded, a few ticks after the game starts: a game that must be
  deterministic from its first tick waits for `Scripts::status` to say `Running` before starting its rules.
- The watchdog is a thread outside the job system, documented as such: it only sleeps and checks one atomic.
- Saving any module runs the file of every script again: free in development, never happens in shipped games.
- Building the engine needs a C++ compiler (MSVC on Windows, `g++` or `clang` on Linux), which both CI runners have.

## Rejected alternatives
- **Counting instructions in the interrupt**: deterministic stops, but every loop iteration and call pays the
  interrupt through `mlua`, three times the cost of a tight loop. A limit only broken scripts reach does not need
  to be deterministic.
- **Reading modules from the disk when required**: simpler `require`, but it reads files on the simulation's
  thread, compiles there, and needs its own hot reload; through `Assets<Script>`, modules load in the background
  and reload like every asset.
- **One VM per script**: complete isolation, but modules could not be shared, and each VM costs its memory and its
  watchdog; separate globals in one VM isolate scripts enough.
- **A global `require` of paths from the content's root** (`require("scripts/format")`): simpler, but editors
  (luau-lsp) resolve Luau's own relative form, which type checking and completion (#113) rely on.
- **Calling `start` again after each reload**: resets what the script set up, which keeping `state` exists to
  avoid.
