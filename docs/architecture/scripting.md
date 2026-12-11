# Scripting

> Crate `fresnel_script`. Decisions: [ADR 0009](../decisions/0009-luau-scripting.md),
> [ADR 0059](../decisions/0059-luau-integration.md).

## Split of responsibilities

| Rust (engine core) | Luau (gameplay) |
|---|---|
| ECS, job system, physics, rendering, audio, assets | Game rules, abilities, AI behaviors, quests, dialogues, UI logic |
| Anything that runs over thousands of entities per frame | Event-driven logic, per-entity behaviors with moderate counts |
| Performance-critical systems | Anything the founder may want to tweak without recompiling |

Rule of thumb: if a script loop runs over thousands of entities every frame, that loop belongs in Rust and is exposed to Luau
as a single batched call.

## Usage

A game mounts its content, then adds its scripts by path:

```rust
let mut app = App::new(AppSettings::new(seed));
app.world_mut().insert_resource(content); // the game's VirtualFileSystem
fresnel_script::add_script(&mut app, &VirtualPath::new("scripts/hole.luau")?)?;
```

The first `add_script` adds the `Scripts` resource and two simulation stages: `script.files` loads and reloads the
script files (`Assets<Script>`), `script.run` runs the scripts, in the order they were added. Both run at each
tick, so a headless server runs scripts too. Game stages added after them see what the scripts did in the tick.

A script is a `.luau` file returning a table of its functions, all optional (provisional until the script API,
[#113](https://github.com/PolyFacto/Fresnel/issues/113)):

```lua
local format = require("./format") -- scripts/format.luau

local hole = {}

function hole.start(state) -- once, before the first tick
    state.strokes = 0
end

function hole.tick(state) -- at each tick of the simulation
    state.strokes += 1
end

return hole
```

- `state` is the script's own table: what it keeps from one tick to the next, kept when the script reloads. Locals
  of the file start over at each reload.
- Functions are read when the file runs: replacing `hole.tick` later changes nothing.
- `Scripts::status(path)` says where a script stands: `Loading` (its file or a module it requires is not loaded
  yet), `Running`, or `Stopped` (an error stopped it).

### `require`

Luau's require-by-string, resolved in the game's content from the requiring file: `require("./format")` in
`scripts/hole.luau` reads `scripts/format.luau`, `require("../shared/util")` reads `shared/util.luau`. Modules are
loaded once and shared by every script requiring them. A module not loaded yet is asked for, and the requiring
script waits for it: its file runs again at each tick until every module it requires is loaded. Require modules at
the top of the file: a `require` inside a function cannot wait.

Not supported: aliases (`@name/...`), `.luaurc` configuration files, `init.luau` directory modules.

## Sandboxing and authority

- **One virtual machine per app**, each script with globals of its own: names a script sets stay in its globals,
  names it reads and never set come from Luau's, which are read-only, as are the libraries. A script cannot change
  what another sees.
- **Libraries**: Luau's pure ones only (`math`, `string`, `table`, `buffer`, `vector`, `bit32`, `utf8`,
  `coroutine`). No `os` (clock, date), `debug`, `loadstring`, `getfenv`, `setfenv`; no file, system or network
  access: only what the engine exposes. Required for modding ([ADR 0013](../decisions/0013-modding-support.md)).
- **`print`** writes its arguments to the engine's log, at the info level, after the script's path and line.
- **Execution limit**: a call into a script running longer than **250 ms** is stopped at its next loop iteration
  or function call, by a watchdog thread checking every 50 ms. Correct scripts pay nothing for it: the virtual
  machine only checks for an interrupt once the watchdog asks for one.
- **Memory limit**: 64 MiB for all the scripts of a game; past it, the allocation fails with an error in the script
  that asked for it.
- Scripts know whether they run on the **server** (authoritative gameplay) or the **client** (cosmetics, UI),
  see [ADR 0012](../decisions/0012-multiplayer-ready-architecture.md). (With the script API.)
- Scripts never contain user-facing text: they reference localized string IDs ([ADR 0014](../decisions/0014-localization.md)).

### Determinism

Scripts run in the simulation, at its fixed timestep, in the order they were added. They read no clock.
`math.random` is seeded from the app's seed through the random stream `script.random`: the same seed draws the same
numbers; `math.randomseed` is removed.

Left to the script API: iterating tables keyed by tables or functions (their order depends on addresses),
`tostring` of tables and functions, and the precision of `math`'s functions across platforms.

The watchdog stops a call after a wall-clock time: only broken scripts reach it, but a replay of a session in which a
script was stopped may differ.

## Errors

Errors never stop the game. They are logged with the script's path and line:

| What fails | What happens |
|---|---|
| The file does not compile (syntax error) | Its load fails, logged with the line; a reload keeps the previous version. The script waits for a fix. |
| Its file raises an error, returns no table, or requires a module that failed to load | The script stops, unless a previous version runs: that one keeps running. |
| `start` or `tick` raises an error, or is stopped by the watchdog | The script stops, with its traceback in the log. What `start` set before failing is dropped, so that it runs again from scratch. |

A stopped script runs again once its file, or a module it requires, changes. The other scripts run on.

## Hot reload

- **Luau scripts** reload while the game runs, through the content's hot reload ([ADR 0035](../decisions/0035-hot-reload.md),
  the `dev` feature): a saved script compiles in the background, then runs its file again at the next tick. Its
  `state` stays, `start` does not run again; a stopped script runs again. A saved module makes every script run its
  file again.
- **Assets** (sprites, sounds, scenes, UI): reloaded while running.
- **Rust code**: requires a recompile and restart (Rust hot reload is out of scope for now).

## Performance

| Benchmark (`cargo bench -p fresnel_script --bench script_call`) | Intel Core i9-9900K, December 2026 |
|---|---|
| A tick of an app with scripting and nothing to call (`no_script`) | 1.8 µs |
| 100 scripts with an empty `tick` (`empty_tick/100`) | 17.1 µs: about 150 ns per script |
| A `tick` summing 10,000 numbers in a loop (`loop_tick/10000`) | 112 µs: about 11 ns per iteration |

Profiling zones: `script.call` around each call into a script, `script.run_file` around each run of a script's
file. Counters: `script.calls`, `script.scripts` (scripts the game runs), `script.memory_bytes` (memory of every
script).

The Luau virtual machine adds about 70 s to a clean build of the engine (C++, compiled once, then cached) and about
1.5 MB to an executable.

## Demo

`cargo run -p fresnel_script --example script_demo --release --features dev,profiling` runs three scripts in the
console, edited while it runs from `target/script_demo/content`: a counter using a module, a script failing with
its line, and an endless loop stopped.

## Open points

- Script API design ([#113](https://github.com/PolyFacto/Fresnel/issues/113)): how scripts access entities and
  components, events, attaching scripts to entities and scenes, type definitions, error reporting in the editor.
- Luau native code generation for hot paths.
