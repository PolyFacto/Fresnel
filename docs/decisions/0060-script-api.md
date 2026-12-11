# 0060 — Script API v1: entities as numbers, one global per component, events as `on_<name>` handlers, two VMs

- **Status**: Accepted
- **Date**: 2026-12-11

## Context
[ADR 0059](0059-luau-integration.md) put Luau in the engine: scripts load, run, fail and reload, but see nothing of
the game. [Issue #113](https://github.com/PolyFacto/Fresnel/issues/113) gives them the game: entities and their
components, the engine's events and their own, input, randomness and math that give the same results on every
machine ([ADR 0056](0056-collisions-v1-rolling-sphere-and-blender-collision.md)), scripts attached to entities, and
both sides of [ADR 0012](0012-multiplayer-ready-architecture.md): gameplay in the simulation, cosmetics in the
presentation. Mods use the same API ([ADR 0013](0013-modding-support.md)), so its shape is hard to change once games
ship on it.

The founder writes scripts, does not write Rust: the API must read like the game (`PointLight[torch].intensity_lm =
800`), fail with the script's line and a sentence, and be completed by the editor.

## Decision
- **An entity is a number**: its slot index plus its generation's low 21 bits times 2³², exact in a Luau number,
  equal for the same entity, usable as a table key, printable. A number whose entity was despawned, or whose slot
  was reused, matches nothing. No entity object: nothing to keep alive, nothing to compare by address.
- **One global per component**, indexed by entity: `Position[ball]` is a `vector`, `PointLight[torch]` a view whose
  fields read and write the component in place (`PointLight[torch].intensity_lm += 100`). Reading a component the
  entity lacks gives `nil`; assigning a table adds or changes the component (`PointLight[e] = { intensity_lm = 800
  }`, the fields left out keep their defaults), `nil` removes it. Writing `Position` moves the entity, drawn sliding
  there; `Position.teleport(e, p)` moves it at once. A component's **methods** are functions of its global, taking
  the entity first: `Ball.shoot(ball, v)`, like `get_many` and `set_many`; the same form for every component, no
  method syntax to remember.
- **Components are exposed by the crate that owns them**, through `ScriptComponent`: a name, then fields (getter,
  setter), read-only fields, methods and a constructor, written once in Rust; `register_component` adds it to the
  app's `ScriptApi`. `fresnel_script` exposes `Position`, `Tags`, `Script` and `PresentationScript`;
  `fresnel_physics` `Ball` and `Trigger`; `fresnel_render` `PointLight`, `Sprite` and `AnimatedSprite`. A game
  exposes its own the same way. Values crossing into Luau are plain (`ScriptValue`: nil, boolean, number, string,
  vector, entity, list): no Rust object lives in a script.
- **The engine's globals**: `world` (`spawn`, `despawn`, `exists`, `query(...)`, `tagged(tag)`), `scene.entity(path,
  number)` (an entity of a spawned scene, by its number in the file), `events.send(name, fields?, target?)`, `input`
  (`is_pressed`, `just_pressed`, `just_released`, `axis`, by the action's name), `time` (the side's clock) and
  `script.side`. Every list of entities is sorted: iteration order never depends on memory.
- **Events are handlers**: a script's table holds `on_<name>(state, event)` functions; an event is a name, plain
  fields and an optional target entity. Game scripts handle every event; the scripts attached to an entity handle
  only the events targeting it. The engine's events (`ball_shot`, `ball_contact`, `ball_rest`, `trigger_entered`,
  `trigger_left`) are reported by their crates before the scripts run, so they are handled in the tick they happen;
  an event a script sends is handled at the next run of the scripts, so no chain of events loops within a tick.
  The presentation's scripts receive the simulation's events too.
- **Attaching**: game scripts are added by path (`add_script`); an entity runs a script with the scene component
  `Script: "scripts/torch.luau"`, one instance per entity, with its own `state` (`state.entity` is its entity),
  started when the entity appears, dropped when it is despawned. No separate scene-script mechanism: a scene
  attaches its scripts to its entities.
- **Two sides, two VMs**: the simulation's scripts (`add_script`, `Script`) run at each tick, in the exclusive
  system of the `script.run` stage, for gameplay; the presentation's (`add_presentation_script`,
  `PresentationScript`) run once per frame in `script.presentation`, for what only the screen shows, and a server
  never runs them. Each side has its own VM, its own random stream, its own watchdog and memory limit, so a
  cosmetic script cannot touch the simulation's state, and the simulation's stay deterministic whatever the frame
  rate. Supersedes ADR 0059's "one VM per app".
- **Input through commands**: the input crate fills an `ActionSnapshot` (every action's state, by name) before each
  tick, sent to the simulation as a command, as all gameplay input is (ADR 0012): a replay sends it again. The
  presentation reads one filled before the frame. `fresnel_script` does not depend on `fresnel_input`.
- **Deterministic math**: `math.sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `log`, `log10`, `pow`,
  `sinh`, `cosh`, `tanh` and `vector.angle` are replaced by `fresnel_core::math::deterministic`, fdlibm's
  algorithms using only `+ − × ÷` and `sqrt`, which IEEE 754 rounds the same everywhere. The compiler is told they
  are not built in, so it neither folds them at compile time nor calls the platform's C library through its fast
  path. Luau's `^` operator is the one exception (it calls the C library's `pow`): scripts use `math.pow`.
- **Batched access**: `world.query("Position", "Orb")` returns the sorted list of entities once;
  `Component.get_many(list, field?)` and `set_many(list, values, field?)` read and write a component of many
  entities in one call. A loop over thousands of entities belongs in Rust anyway.
- **Type definitions**: `type_definitions(world)` writes a `fresnel.d.luau` file from the registered components,
  events and globals, which luau-lsp reads for checking and completion; it is generated, never maintained by hand.
- **Hot reload keeps everything**: a reloaded script keeps its `state`, every instance on entities keeps its own,
  and the entities and components scripts made stay.
- **`ecs`: exclusive systems** (`Schedule::add_exclusive_system`), run with `&mut World` after a stage's parallel
  systems and commands: scripts reach any component, which no static system signature can declare.
- **`physics`: trigger zones and the shot event**: `Trigger { size_m }`, a box around the entity's `Position`, reports
  the balls whose center enters or leaves it, sorted (`TriggerEvents`); `BallEvent::Shot` opens the tick a shot ball
  starts moving.

## Consequences
- Scripts read like the game: `PointLight[torch].intensity_lm = 800`, `Ball.shoot(ball, v)`, `function
  hole.on_trigger_entered(state, event)`. Mistakes fail with the script's line and a sentence (`Probe has no field
  valeu (its fields: value, label, total)`), and stop that script only.
- Each component access crosses from Luau to Rust: about 240 ns (i9-9900K, `cargo bench -p fresnel_script --bench
  script_call`), most of it `mlua`'s crossing and the values' conversion, the world's lookup about 30 ns. Batched
  calls save only 15 % today. Fine for game rules and per-entity behaviors, a few hundred accesses per tick; crowds
  stay in Rust. During a run the world is moved into the VM's app data, so that an access borrows it directly: a
  scoped userdata, checked and cloned at each access, cost 40 % more.
- The engine crates exposing components depend on `fresnel_script`, and so on Luau: `fresnel_physics` and
  `fresnel_render` build its VM even in a game without scripts.
- The simulation's scripts run alone in their stage (exclusive): nothing runs beside them. Their cost adds to the
  tick's critical path.
- Rendering components are registered by `add_render_systems`: a headless server does not know them, so a
  simulation script naming `PointLight` fails there. Cosmetics belong in presentation scripts, which a server never
  runs.
- An event sent by a script is handled a tick later: chains of events take a tick per link, never loop.
- Every entity's script instance costs a Luau table; thousands of scripted entities would cost thousands of calls
  per tick: one game script over a `world.query` is the batched form.

## Rejected alternatives
- **Entity objects (userdata) with methods** (`ball:shoot(v)`): reads well, but each object must be created,
  garbage-collected and compared by identity, and a stale object outlives its entity silently. Numbers are free,
  printable, valid table keys, and their staleness is checked at each use.
- **Components as Luau tables copied in and out** (`local light = get(e, "PointLight")` then `set`): a forgotten
  `set` loses the change, and copies cost allocations. Views write in place.
- **Method syntax on views** (`Ball[ball]:shoot(v)`): one more form to learn, and a view for a component without
  fields would exist only for it; `Ball.shoot(ball, v)` is uniform.
- **One VM for both sides**: simpler, but presentation scripts could change simulation state, and their memory,
  random draws and errors would mix with the simulation's.
- **Events delivered immediately, within the tick**: scripts sending events to each other could loop forever in a
  tick, and the order of handlers would depend on who sent first.
- **Scene scripts as a separate mechanism**: an entity carrying `Script` does the same with one concept less.
- **Generic reflection of every component**: exposes engine internals (handles, caches) and their names; each crate
  choosing what scripts see keeps the API small and stable for mods.
- **Platform math with a lint against it**: scripts would differ across machines silently; replacing the functions
  costs nothing to write and makes the default right.
