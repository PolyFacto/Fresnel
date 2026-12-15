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

A game mounts its content, then adds its scripts by path, after the engine crates whose events they handle
(`fresnel_physics::add_balls`) and before its own stages:

```rust
let mut app = App::new(AppSettings::new(seed));
app.world_mut().insert_resource(content); // the game's VirtualFileSystem
fresnel_physics::add_balls(&mut app, &ball_settings, &surfaces);
fresnel_script::add_script(&mut app, &VirtualPath::new("scripts/hole.luau")?)?; // simulation
fresnel_script::add_presentation_script(&mut app, &VirtualPath::new("scripts/look.luau")?)?; // presentation
```

Scripting of a side comes with its first script (`add_scripting::<Simulation>` adds it alone, for a game whose
scripts are all attached to entities): the `Scripts<S>` resource, its `ScriptEvents<S>`, and a stage whose exclusive
system runs the side's scripts: `script.run` at each tick of the simulation, `script.presentation` once per frame.
The simulation's stage `script.files` loads and reloads the script files (`Assets<ScriptFile>`) for both sides, so a
headless server loads them too.

A script is a `.luau` file returning a table of its functions, all optional:

```lua
local format = require("./format") -- scripts/format.luau

local hole = {}

function hole.start(state) -- once, before its first tick
    state.strokes = 0
end

function hole.tick(state) -- at each tick of the simulation (each frame in the presentation)
    if input.just_pressed("demo.reset") then
        state.strokes = 0
    end
end

function hole.on_ball_shot(state, event) -- handles the event `ball_shot`
    state.strokes += 1
    print(format.strokes(state.strokes))
end

return hole
```

- `state` is the script's own table: what it keeps from one tick to the next, kept when the script reloads. Locals
  of the file start over at each reload.
- Functions are read when the file runs: replacing `hole.tick` later changes nothing.
- At each run: `start` where it has not run yet, then the handlers of each event, in the order sent, then `tick`.
- `Scripts::<S>::status(path)` says where a script stands: `Loading` (its file or a module it requires is not loaded
  yet), `Running`, or `Stopped` (an error stopped it).

### Scripts attached to entities

An entity runs a script with the scene component `Script: "scripts/torch.luau"` (simulation) or
`PresentationScript: "scripts/cup_zone.luau"` (presentation), or the same components added from Rust or a script.
Each entity has its own instance: its own `state`, where `state.entity` is its entity, `start` run once for it. Its
script runs while the entity exists; a despawned entity's instance is dropped. An entity's scripts handle the events
targeting it only (a zone's `on_trigger_entered`); game scripts handle every event.

### The scene owns what is placed

**A script animates what the scene placed, it never replaces it.** What the founder sets in the editor (a torch's
color, range, brightness, a lantern's glow) is what plays: a presentation script modulates the scene's values, a
share of them, and keeps no constants of its own for them. The scene holds an animated value at its fullest, as it
is meant to be seen while editing (a torch lit); the script scales it down (out, flickering, fading in). What the
game spawns in code (the ball and its light) has no scene values: its script gives them.

Writing a whole component (`PointLight[torch] = TORCH_LIGHT`) or a field with a script's constant
(`.intensity_lm = 60`) breaks the rule: the editor's values are saved, then overwritten as soon as the game runs.
The mini golf demos scale fields with a module, `scene_values.luau` (in `examples/minigolf_kit/content/scripts`):

```lua
local scene_values = require("./scene_values")

-- The torch at `brightness` (0 to 1) times the intensity its scene gave it; its color and range untouched.
scene_values.scale(state, PointLight, torch, "intensity_lm", brightness)
```

It reads the scene's value the first time, and again whenever the field no longer holds what it last wrote: the
scene's file reloaded while the game runs. A field whose new value is exactly what it last wrote is not seen as
changed until the game starts again.

## The API

Decided in [ADR 0060](../decisions/0060-script-api.md). The engine writes the type definitions of everything below,
for the components and events the game registered, with `fresnel_script::type_definitions(world)`: a game saves
them as `fresnel.d.luau`, which luau-lsp reads (its `luau-lsp.types.definitionFiles` setting) to check and complete
scripts in the editor.

### Entities

An entity is a **number**: equal for the same entity, usable as a table key, printable. A number whose entity was
despawned matches nothing: reading its components gives `nil`.

| Call | Does |
|---|---|
| `world.spawn({ Position = p, Tags = { "orb" } })` | A new entity, with the components of the table, by name |
| `world.despawn(e)` | Despawns it, if it exists |
| `world.exists(e)` | Whether it exists |
| `world.query("Position", "Ball")` | Every entity with all the components named, sorted |
| `world.tagged("torch")` | Every entity whose `Tags` hold the tag, sorted |
| `scene.entity("scenes/hole.scene.ron", 12)` | Entity 12 of that scene file, once spawned; `nil` before |

### Components

Each component the game exposes is a global, indexed by entity:

```lua
Position[ball] = Position[ball] + vector.create(0, 0.1, 0) -- a value component: a vector
Position.teleport(ball, tee)                                -- a method: the entity first
PointLight[torch].intensity_lm += 100                       -- a component with fields: a view, written in place
PointLight[lamp] = { intensity_lm = 50, range_m = 1 }       -- adds it (or changes those fields)
PointLight[lamp] = nil                                      -- removes it
if not PointLight[orb] then ... end                         -- nil when the entity lacks it
local points = Position.get_many(orbs)                      -- batched: one call for many entities
Position.set_many(orbs, points)
local levels = PointLight.get_many(torches, "intensity_lm") -- batched, one field
```

| Component | Crate | Scripts see |
|---|---|---|
| `Position` | `fresnel_script` (`fresnel_app`'s) | A `vector`, in meters; writing it moves the entity, drawn sliding there between ticks. `Position.teleport(e, p)` moves it at once. |
| `Tags` | `fresnel_script` | A list of strings: `Tags: ["torch"]` in scenes, found with `world.tagged` |
| `Script`, `PresentationScript` | `fresnel_script` | The path of the entity's script |
| `Ball` | `fresnel_physics` | `velocity`, `angular_velocity` (vectors), `is_at_rest` and `ground` (the name of the surface it rolls on, nil in the air), read only; `Ball.shoot(e, v)`, `Ball.set_velocity(e, v)` (`vector.zero` stops it), `Ball.add_acceleration(e, a)`; `Ball = {}` places a new ball, `Ball[e] = nil` takes it out of play |
| `Trigger` | `fresnel_physics` | `size_m` (vector) |
| `PointLight` | `fresnel_render` | `color` (vector: red, green, blue), `intensity_lm`, `range_m`, `casts_shadows`; spawned white, dark and reaching 5 m until given its fields |
| `SpotLight` | `fresnel_render` | As `PointLight`, and `cone_angle`, `cone_blend`, `aim_heading`, `aim_elevation` (angles in radians); spawned white, dark, reaching 5 m, in Blender's cone (45°, blend 0.15), shining straight down until given its fields. Scripts animate its aim; the scene keeps its values |
| `AreaLight` | `fresnel_render` | As `PointLight`, and `width_m`, `height_m`, `aim_heading`, `aim_elevation` (radians); spawned white, dark, reaching 5 m, 1 × 1 m, shining straight down until given its fields. Scripts animate it; the scene keeps its values |
| `Sprite` | `fresnel_render` | `tint` (vector), `emission_nits` |
| `AnimatedSprite` | `fresnel_render` | `heading` (radians), `tint`, `emission_nits` |
| `ShowsThrough` | `fresnel_render` | `color` (vector); spawned white (`ShowsThrough[ball] = {}`), removed with `nil` |
| `Decal` | `fresnel_render` | A mark laid on the world ([rendering.md](rendering.md#decals)): `sprite` (the image's path in the content; writing one loads it), `aim_heading`, `aim_elevation` (radians), `scale`, `depth_m`, `opacity`, `albedo_weight`, `normal_weight`, `orm_weight`, `emission_nits`, `fade_in_secs`, `lifetime_secs` (nil: it stays), `fade_out_secs`. Spawned with a `sprite`: a scorch under a click, `world.spawn({ Position = point, Decal = { sprite = "sprites/scorch/sprite.ron", lifetime_secs = 30, fade_out_secs = 2 } })` |
| `Volume` | `fresnel_volumes` | `shape` (`"Box"`, `"Cylinder"`, `"Sphere"` or `"Everywhere"`), its sizes, nil where the shape lacks them (`size_m` and `heading`, radians, for a box; `radius_m` for a cylinder or a sphere; `height_m` for a cylinder), `margin_m`, `priority`; spawned global (`Volume = { shape = "Sphere", radius_m = 3 }` places a sphere); a new `shape` starts at its default size (a 1 m cube, a cylinder of 1 m radius and 2 m high, a sphere of 1 m radius) ([volumes.md](volumes.md#from-luau)) |
| `PostProcess` | `fresnel_render` | A volume's look ([rendering.md](rendering.md#post-processing)): `exposure_ev100`, `bloom_intensity`, `reflection_intensity`, `reflection_max_roughness`, `temperature_k`, `tint`, `lift_base`, `lift_color`, `gamma_base`, `gamma_color`, `gain_base`, `gain_color` (colors as vectors), `saturation`, `vignette`, `film_grain`; each nil while unset, unset by writing nil; spawned with none set. A red flash on a missed shot, from a presentation script: `world.spawn({ Volume = { priority = 100 }, PostProcess = { gain_color = vector.create(4, 0.2, 0.2) } })`, a global volume over every other, its `gain_color` brought back to white over a few frames, then despawned |
| `Fog` | `fresnel_render` | A volume's mist ([rendering.md](rendering.md#height-fog)): `density`, `height_m`, `falloff_m`, `color` (a vector), `height_variation_m`, `density_variation`, `swirl_size_m` ([noise](rendering.md#fog-noise)); each nil while unset, unset by writing nil; spawned with none set. A mist rising in a pit when its gate opens: `Fog[pit].density = 0.6 * t`, `t` growing from 0 to 1 over a few seconds |
| `AmbientLight` | `fresnel_render` | The scene's ambient light, or a volume's ([rendering.md](rendering.md#the-ambient-light-by-place)): `sky`, `ground` (vectors), `illuminance_lux`; each nil while unset, unset by writing nil; spawned with none set. A crypt going dark as its torches die: `AmbientLight[crypt].illuminance_lux = 5 * (1 - t)` |

Rendering components and `Volume` are registered by `add_render_systems`: a headless server does not know them.
Write them from presentation scripts.

A game exposes its own components by implementing `ScriptComponent` and calling `register_component::<C>(world)`
before its scripts run:

```rust
impl ScriptComponent for Probe {
    const NAME: &'static str = "Probe";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .field("value", |probe| probe.value, |probe, value| probe.value = value)
            .read_only("total", |probe| probe.total)
            .method("add", |probe, amount: f32| probe.total += amount)
            .constructed_by(Probe::default);
    }
}
```

A component is a single value (`value(get, set, new)`, like `Position`) or has fields; a component without
constructor cannot be added by scripts. `read_only_in_world(name, get)` gives a field computed from the component
and the world (`Ball.ground`: the surface's name, from the static world), nil when `get` gives `None`.
`asset_field(name, get, set)` gives a field naming an asset (`Decal.sprite`): scripts read the asset's path in the
content, and writing a path loads the asset if it is not loaded yet; nil for an asset made in code.
`field_or_nil(name, get, set)` gives a field the component may leave unset (`PostProcess`'s, `Fog`'s and `AmbientLight`'s, an `Option`): nil
while `None`, set to `None` by writing nil. `optional_field(name, get, set)` gives a field only some of the component's values have (a volume's `radius_m`,
which a box lacks): nil where `get` gives `None`, and the error `set` returns where it cannot be written, which
stops the script at its line. Fields given together in a table (`Volume = { radius_m = 3, shape = "Sphere" }`) are
set in the order the component describes them, whatever the table's: a shape before its sizes. Field types are those
implementing `ScriptType`: `f32`, `i32` (whole numbers only), `bool`, `String`, `Vec3` (`vector`), `Entity`,
`VirtualPath`, `Vec<String>`, `fresnel_render::Color`.

### Events

A script handles the event `name` in its function `on_<name>(state, event)`; `event.name` is its name,
`event.target` its target entity if any, and its fields are the event's. Engine events are handled in the tick they
happen; an event a script sends is handled at the next run of the scripts (the next tick, or frame), so chains of
events never loop within a tick.

```lua
events.send("torch_lit", { brightness = 800 })   -- every game script
events.send("hit", { damage = 3 }, enemy)         -- also the scripts attached to `enemy`
```

| Event | Fields | Target |
|---|---|---|
| `ball_shot` | `ball` | The ball: shot, it starts moving in this tick |
| `ball_contact` | `ball`, `surface` (its material's name), `impact_speed_m_per_s` | The ball |
| `ball_rest` | `ball` | The ball |
| `trigger_entered` | `trigger`, `ball` | The zone: a ball's center entered it |
| `trigger_left` | `trigger`, `ball` | The zone: a ball's center left it, or the ball was despawned in it |

A crate reports its events with `register_events(world, source, types)`: `source` runs before the simulation's
scripts, reading the tick's events; `types` describe them for the type definitions. The presentation's scripts
receive every event the simulation's handled.

### Input, time, side

| Call | Gives |
|---|---|
| `input.is_pressed(action)`, `just_pressed`, `just_released` | A button action's state, by its name in the game's bindings (`"demo.reset"`); since the previous tick in the simulation, the previous frame in the presentation |
| `input.axis(action)` | An axis action's direction: x right, y up, z 0 |
| `time.tick()`, `time.step_secs()` | Simulation only: the running tick, the tick's duration |
| `time.frame_secs()`, `time.interpolation()` | Presentation only: the frame's duration, how far between two ticks it is drawn |
| `script.side` | `"simulation"` or `"presentation"` |

The simulation reads input through commands (`InputCommands<ActionSnapshot>`, sent by `fresnel_input` before each
tick), as all gameplay does: a replay plays the same. An unknown action's name stops the script with an error.

### Libraries

An engine service reaches the scripts of one side as a library: a global table of functions, typed in the
definitions file with the side that has it ([ADR 0063](../decisions/0063-sounds-in-the-world.md)).

| Library | Crate | Side | Does |
|---|---|---|---|
| `audio` | `fresnel_audio` | Presentation | Plays sounds, placed in the world ([audio.md](audio.md#from-luau)) |
| `volumes` | `fresnel_volumes` | Presentation | `volumes.weight(volume)`: the volume's weight at the reference point, as of the last frame drawn ([volumes.md](volumes.md#from-luau)); never the simulation's, which must not depend on the camera |

A crate registers a `Library` (a name, a description, its types, its `LibraryFunction`s) with
`register_library::<Presentation>(world, &LIBRARY)` (or `Simulation`). Each function receives the world and its
`Arguments`: plain values by position (`get::<T>(index, world)`, `optional`), and a last table of named options
(`option::<T>(name, world)`), whose names it checks (`check_options`): a misspelt option stops the script at its
line, as an error does. A library's name must differ from every component's.

## Sandboxing and authority

- **One virtual machine per side**: the simulation's and the presentation's ([ADR 0060](../decisions/0060-script-api.md)).
  In each, every script has globals of its own: names a script sets stay in its globals, names it reads and never
  set come from the engine's (components, `world`...) then Luau's, all read-only, as are the libraries. A script
  cannot change what another sees.
- **Libraries**: Luau's pure ones only (`math`, `string`, `table`, `buffer`, `vector`, `bit32`, `utf8`,
  `coroutine`). No `os` (clock, date), `debug`, `loadstring`, `getfenv`, `setfenv`; no file, system or network
  access: only what the engine exposes. Required for modding ([ADR 0013](../decisions/0013-modding-support.md)).
- **`print`** writes its arguments to the engine's log, at the info level, after the script's path and line.
- **Execution limit**: a call into a script running longer than **250 ms** is stopped at its next loop iteration
  or function call, by a watchdog thread checking every 50 ms. Correct scripts pay nothing for it: the virtual
  machine only checks for an interrupt once the watchdog asks for one.
- **Memory limit**: 64 MiB for the scripts of each side; past it, the allocation fails with an error in the script
  that asked for it.
- **Authority** ([ADR 0012](../decisions/0012-multiplayer-ready-architecture.md)): gameplay runs in the simulation's
  scripts, which a server runs; cosmetics in the presentation's, which only clients run. `script.side` tells a
  script where it runs.
- Scripts never contain user-facing text: they reference localized string IDs ([ADR 0014](../decisions/0014-localization.md)).

### Determinism

The simulation's scripts run at its fixed timestep: game scripts in the order they were added, then entity scripts by
entity. They read no clock but `time.tick()`. `math.random` is seeded from the app's seed through the random stream
`script.random` (the presentation's: `script.presentation_random`): the same seed draws the same numbers;
`math.randomseed` is removed.

- **Math**: `math.sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `log`, `log10`, `pow`, `sinh`, `cosh`,
  `tanh` and `vector.angle` give the same bits on every machine (`fresnel_core::math::deterministic`, fdlibm's
  algorithms). **Use `math.pow(x, y)`, not `x ^ y`**: Luau's `^` calls the platform's `pow`. `sqrt`, `abs`, `floor`
  and the arithmetic operators are exact everywhere.
- **Lists of entities** from the engine are sorted; numbers keying tables iterate in an order that depends only on
  the keys.
- Still to avoid in simulation scripts: iterating tables keyed by tables or functions (their order depends on
  addresses), and `tostring` of tables and functions.

The watchdog stops a call after a wall-clock time: only broken scripts reach it, but a replay of a session in which a
script was stopped may differ.

## Errors

Errors never stop the game. They are logged with the script's path and line:

| What fails | What happens |
|---|---|
| The file does not compile (syntax error) | Its load fails, logged with the line; a reload keeps the previous version. The script waits for a fix. |
| Its file raises an error, returns no table, or requires a module that failed to load | The script stops, unless a previous version runs: that one keeps running. |
| `start`, `tick` or a handler raises an error (an unknown component or field, a wrong type, a read-only field written...), or is stopped by the watchdog | The script stops, with its traceback in the log. What `start` set before failing is dropped, so that it runs again from scratch. |

A stopped script runs again once its file, or a module it requires, changes; a stopped script stops its instances on
every entity. The other scripts run on. Errors name the script's line and what was wrong: ``scripts/hole.luau:12:
`Probe` has no field `valeu` (its fields: value, label, total)``.

## Hot reload

- **Luau scripts** reload while the game runs, through the content's hot reload ([ADR 0035](../decisions/0035-hot-reload.md),
  the `dev` feature): a saved script compiles in the background, then runs its file again at the next tick. Its
  `state` stays, and every entity's instance keeps its own; `start` does not run again; the entities and components
  scripts made stay; a stopped script runs again. A saved module makes every script run its file again.
- **Assets** (sprites, sounds, scenes, UI): reloaded while running.
- **Rust code**: requires a recompile and restart (Rust hot reload is out of scope for now).

## Performance

| Benchmark (`cargo bench -p fresnel_script --bench script_call`) | Intel Core i9-9900K, December 2026 |
|---|---|
| A tick of an app with scripting and nothing to call (`no_script`) | 2.1 µs |
| 100 scripts with an empty `tick` (`empty_tick/100`) | 19.6 µs: about 175 ns per script |
| A `tick` summing 10,000 numbers in a loop (`loop_tick/10000`) | 110 µs: about 11 ns per iteration |
| `Position[e] += step` on 1,000 entities (`position_each/1000`) | 494 µs: about 240 ns per read or write |
| The same with `Position.get_many` and `set_many` (`position_many/1000`) | 421 µs: about 420 ns per entity, read and written |

A component access costs about 240 ns, most of it crossing from Luau into Rust through `mlua` (about 60 ns for an
empty call) and converting the values; the world's own lookup is about 30 ns. Batching saves the crossings but not
the conversions, so only 15 %. A few hundred accesses per tick cost tens of microseconds, right for rules and
per-entity behaviors; a loop over thousands of entities belongs in Rust.

Profiling zones: `script.run` and `script.presentation` around each side's run, `script.call` around each call
into a script, `script.run_file` around each run of a script's file. Counters: `script.calls`, `script.scripts`
and `script.memory_bytes` (the simulation's scripts and their memory), `script.presentation_scripts` and
`script.presentation_memory_bytes`.

The Luau virtual machine adds about 70 s to a clean build of the engine (C++, compiled once, then cached) and about
1.5 MB to an executable.

## Demos

- `cargo run -p fresnel_platform --example minigolf_hole --release --features dev` (the kit's pieces built first):
  one hole in the dark whose rules are scripts in `crates/fresnel_platform/examples/minigolf_hole/content/scripts`,
  edited while it runs. `rules.luau` counts the strokes against the par, puts a ball leaving the course back where it
  was shot from with a stroke added, ends the hole when the ball rests in the cup (taking it out of play), and starts
  again on Enter or Start; `torches.luau` lights a torch when the ball enters its zone, all of them once it is in the
  cup, and sends them out for a new round, through events the scripts send each other (`ball_holed`,
  `hole_started`) and a tag; `lights.luau` (presentation) fades the torches in and flickers them, scaling the lights
  the scene gave them ([The scene owns what is placed](#the-scene-owns-what-is-placed)). The rules write the
  `Scorecard`, a component the demo exposes to scripts and shows with the screen text.
- `cargo run -p fresnel_platform --example minigolf_kit --release --features dev,profiling` (its pieces built first,
  see the example): the hole's rules count strokes, orbs spawned and moved by a script patrol the lane (O adds one),
  L sets a lamp down by the ball, the cup's trigger zone lights the torches around it while the ball is inside, B
  drops a rain of balls, a presentation script plays the hole's sounds (`sounds.luau`, the `audio` library), and
  every script in `crates/fresnel_platform/examples/minigolf_kit/content/scripts` can be edited while it runs. It
  writes the type definitions to `target/minigolf_kit/fresnel.d.luau`.
- `cargo run -p fresnel_script --example script_demo --release --features dev,profiling` runs three scripts in the
  console, edited while it runs from `target/script_demo/content`: a counter using a module, a script failing with
  its line, and an endless loop stopped.

## Open points

- Error reporting in the editor (with the editor).
- Cheaper component access: batched calls converting whole columns without a Luau value per item, should a game
  need more than a few hundred accesses per tick.
- Events from more engine crates (input actions as events, audio, UI) as they come.
- Luau native code generation for hot paths.
