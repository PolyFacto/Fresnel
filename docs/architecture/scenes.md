# Scenes

> Living document. Implemented in `fresnel_assets` ([issue #61](https://github.com/PolyFacto/Fresnel/issues/61)),
> following [ADR 0010](../decisions/0010-scene-format.md) and [ADR 0040](../decisions/0040-scene-files.md). The
> engine's scene components are `Position` (`fresnel_app`), `Sprite`, `AnimatedSprite` and the lights
> (`fresnel_render`).

## Goals

- Scenes are text that the founder, Claude and the editor all read and write: RON, one entity per number, one
  component per name.
- Git diffs of a saved scene show only what changed.
- A mistake in a scene file is reported with its line, never crashes the game, and never half-spawns a scene.
- In development builds, a scene saved while the game runs changes on screen, and the game's references to its
  entities stay valid.

## Usage

```rust
let mut scenes = Assets::<Scene>::new();
let arena = scenes.load(&content, &VirtualPath::new("scenes/arena.scene.ron")?);
let mut spawner = SceneSpawner::new();
spawner.spawn(arena);                        // its entities appear once the file is loaded
let mut registry = SceneRegistry::new();
registry.register::<Health>();               // the game's own components; the engine adds its own
world.insert_resource(scenes);
world.insert_resource(spawner);
world.insert_resource(registry);
world.insert_resource(content);

// Later: the entity numbered 3 in the file, and the file's text as the scene is now.
let door = world.resource::<SceneSpawner>().and_then(|spawner| spawner.entity(arena, 3));
let text = save_scene(&world, arena)?;
```

The renderer's systems (`fresnel_render::add_render_systems`, added by the windowed runner) update the scenes and
spawn them; they add an empty `Assets<Scene>`, `SceneSpawner` and `SceneRegistry` when the game gives none, and
register the engine's components in the registry.

## Files

Scene files end with **`.scene.ron`**: the type reads in the name, and every tool sees RON.

```ron
// The arena: written by hand, saved by the engine in the same form.
(
    entities: {
        1: (
            Position: (-9.0, -9.0, 0.0),
            Sprite: (
                texture: "sprites/pillar.png",
                size: (1.0, 3.0),
            ),
        ),
        2: (
            AnimatedSprite: (
                sprite: "sprites/hero/sprite.ron",
                animation: "idle",
                heading_deg: 90.0,
            ),
            Position: (0.0, 0.0, 0.0),
        ),
    },
)
```

- **Entities** are named by a number, unique in the file. A new entity takes a number not used yet; numbers are
  never reused for another entity, so that what refers to one keeps meaning it. A file whose last entities were
  removed says so: `next_entity: 25,` after the entities, the lowest number none of its entities ever had, written
  only when it is past the last entity's number plus one ([ADR 0069](../decisions/0069-prefabs-copied-and-numbers-never-reused.md)).
- **Components** are named by their scene name (the registry's), each at most once per entity. The value is the
  component's **saved form**: assets by virtual path, angles in degrees, only what describes the scene.
- A field left out takes its default value; a field the form does not have, a value of the wrong type or a path
  breaking a [path rule](assets.md#virtual-paths) is an error with its line and column.
- The file may start with `Scene(`, and hold comments (`//`, `/* */`).

### The engine's components

| Component | Fields | Defaults |
|---|---|---|
| `Position` | The point, in meters: `(x, y, z)` | |
| `Sprite` | `texture` (path), `region` (`(min: (x, y), max: (x, y))`, fractions of the texture), `size` (meters), `anchor` (fractions of the image), `tint` (`(red: 1.0, green: 1.0, blue: 1.0)`, linear), `emission_nits` (the glow's brightness, cd/m²) | Whole texture, bottom center, white, 0 |
| `AnimatedSprite` | `sprite` (path of the packed sprite's description), `animation`, `heading_deg` (compass, 0 faces +Y, 90 faces +X), `tint`, `emission_nits` (the emission's brightness, cd/m²) | Heading 0, white, 100 |
| `ShowsThrough` | `color` of the silhouette its sprite shows as where something hides it ([rendering.md](rendering.md#showing-through)): `ShowsThrough: ()` | White |
| `PointLight` | `color`, `intensity_lm` (lumens), `range_m`, `casts_shadows` | White, no shadows |
| `SpotLight` | `color`, `intensity_lm` (lumens of the bulb its cone masks), `range_m`, `cone_angle_deg` (the cone's full angle, Blender's *Spot Size*), `cone_blend` (0 to 1, Blender's *Blend*), `aim_heading_deg` (where it shines, compass), `aim_elevation_deg` (from the horizon, −90 straight down), `casts_shadows`: `SpotLight: (intensity_lm: 800.0, range_m: 8.0, cone_angle_deg: 45.0, cone_blend: 0.15, aim_heading_deg: 0.0, aim_elevation_deg: -90.0)` | White, no shadows |
| `AreaLight` | `color`, `intensity_lm` (lumens of the whole rectangle, Blender's power with *Normalize* times 683), `range_m` (from the rectangle), `width_m` (horizontal), `height_m`, `aim_heading_deg` (where its lit side faces, compass), `aim_elevation_deg` (from the horizon, −90 straight down), `casts_shadows`: `AreaLight: (intensity_lm: 2000.0, range_m: 6.0, width_m: 1.0, height_m: 0.5, aim_heading_deg: 90.0, aim_elevation_deg: 0.0)` | White, no shadows |
| `DirectionalLight` | `color`, `illuminance_lux`, `heading_deg` (where it stands, compass), `elevation_deg` (above the horizon) | White |
| `AmbientLight` | `sky`, `ground` (colors), `illuminance_lux` (of a surface facing up), each optional: the scene's on an entity without a `Volume`, a place's own next to one, changing what it names: `AmbientLight: (illuminance_lux: 1.0)` ([rendering.md](rendering.md#the-ambient-light-by-place)) | Nothing named |
| `Turn` | Quarter turns counterclockwise seen from above, 0 to 3: `Turn: 1` | |
| `StaticCollider` | The path of a model's collision: `StaticCollider: "sprites/straight/collision.fcol"` | |
| `Trigger` | A trigger zone's box around the entity's position, in meters: `Trigger: (size_m: (0.5, 0.5, 0.4))` | |
| `Volume` | `shape`: `Box(size_m: (x, y, z), heading_deg)` (compass), `Cylinder(radius_m, height_m)`, `Sphere(radius_m)` or `Everywhere`; `margin_m` (the blend margin outside the shape), `priority`: `Volume: (shape: Sphere(radius_m: 3.0), margin_m: 1.0, priority: 1)` ([volumes.md](volumes.md)) | Heading 0, margin 0, priority 0 |
| `PostProcess` | A volume's look, every field optional, left out to keep what the volumes below it give: `exposure_ev100`, `bloom_intensity`, `reflection_intensity`, `reflection_max_roughness`, `temperature_k`, `tint`, `lift_base`, `lift_color`, `gamma_base`, `gamma_color`, `gain_base`, `gain_color`, `saturation`, `vignette`, `film_grain`: `PostProcess: (exposure_ev100: 2.5, gain_color: (red: 1.0, green: 0.9, blue: 0.8), saturation: 0.8)` ([rendering.md](rendering.md#post-processing)) | Nothing named |
| `Fog` | A volume's mist, every field optional: `density` (per meter at `height_m`), `height_m`, `falloff_m`, `color`, and its noise, `height_variation_m`, `density_variation`, `swirl_size_m`: `Fog: (density: 0.6, height_m: 0.1, falloff_m: 0.35, color: (red: 0.85, green: 0.9, blue: 1.0), density_variation: 0.8)` ([rendering.md](rendering.md#height-fog)) | Nothing named |
| `Tags` | Names scripts find the entity by: `Tags: ["torch"]` | |
| `Script`, `PresentationScript` | The path of the script the entity runs, in the simulation or the presentation: `PresentationScript: "scripts/cup_zone.luau"` | |

Optional fields are written bare, as `exposure_ev100: 2.5`: the files are read and written with RON's implicit
`Some`, and `Some(2.5)` reads as well; a field left out is `None`.

`Turn` (`fresnel_app`) turns a piece of the static world as it was modeled, by quarter turns
([ADR 0057](../decisions/0057-collision-file-and-turned-pieces.md)): its animated sprite shows it from the direction
its front then faces, its own `heading_deg` ignored, and its collision turns with it, exactly. A piece is placed with
its `Turn`, even 0: without one, its sprite shows its `heading_deg`, 0 facing +Y, its back, while its collision stays
as modeled. `StaticCollider` (`fresnel_physics`, [physics.md](physics.md#collisions-v1)) is registered with
`Position` and `Turn` by `fresnel_physics::add_static_world` (or `register_scene_components`), before the scenes
spawn, with `Trigger`. `Tags`, `Script` and `PresentationScript` (`fresnel_script`,
[scripting.md](scripting.md#scripts-attached-to-entities)) are registered when scripting is added.

`Volume` (`fresnel_volumes`) is registered by `add_render_systems`, as the rendering's components are; a global
volume, `Volume: (shape: Everywhere)`, needs no `Position`.

An animated sprite starts its animation when spawned: its time is not written. Lights are described in
[rendering.md](rendering.md#lighting): a scene carries its sun and its ambient light on any entity.

```ron
        7: (
            AmbientLight: (
                sky: (red: 0.3, green: 0.4, blue: 0.7),
                ground: (red: 0.2, green: 0.2, blue: 0.2),
                illuminance_lux: 1.5,
            ),
            DirectionalLight: (illuminance_lux: 1.0, heading_deg: 135.0, elevation_deg: 50.0),
        ),
        8: (
            PointLight: (color: (red: 1.0, green: 0.6, blue: 0.3), intensity_lm: 800.0, range_m: 8.0),
            Position: (2.0, 1.0, 1.5),
        ),
```

## Components

A component becomes a scene component by implementing `SceneComponent`, and is made known to scenes by registering
it in the `SceneRegistry` resource (which also tells what an entity holds, `names_of`: the editor's entity list
filters on it):

```rust
struct Badge { number: Handle<Number>, label: String }
impl Component for Badge {}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]                                       // a misspelled field is an error
struct SavedBadge {
    number: VirtualPath,                                            // assets by path
    #[serde(default)]                                               // files may leave it out
    label: String,
}

impl SceneComponent for Badge {
    const NAME: &'static str = "Badge";                             // its name in files: never change it
    type Saved = SavedBadge;

    fn from_saved(saved: SavedBadge, context: &mut SceneLoadContext) -> Self {
        Self { number: context.load(&saved.number), label: saved.label }   // starts loading the asset
    }

    fn to_saved(&self, context: &SceneSaveContext) -> Result<SavedBadge, SaveProblem> {
        Ok(SavedBadge { number: context.path(self.number)?, label: self.label.clone() })
    }
}
```

- The scene name is unique: registering two types under one name panics (a bug). Registering a type again does
  nothing.
- The saved form writes **every field**: the scene writer leaves out those at their default value itself (see
  [Saving](#saving)), and the editor's inspector shows them all. A field files may leave out takes
  `#[serde(default)]` (or `default = "..."`); none takes `skip_serializing_if`.
- `SceneLoadContext::load` loads an asset into the world's `Assets<T>` (added empty if missing), like
  `Assets::load`. `SceneSaveContext::path` gives an asset's path, or fails for an asset made in code.

## Spawning

1. `Assets<Scene>` loads the file in the background ([assets.md](assets.md#loading)) and checks its structure: RON,
   each entity once, each component of an entity once. A file failing this fails to load, with its line.
2. `spawn_scenes`, a presentation system (`assets.spawn_scenes`), finds the scenes asked for that became ready, and
   records a command that spawns them when the stage's commands apply.
3. Every component of the file is read through the registry. If any cannot be (an unknown name, an invalid value),
   **nothing is spawned**, and each problem is logged.
4. Otherwise each entity is spawned, in increasing order of number, with its components:
   `` scene `scenes/arena.scene.ron`: 20 entities spawned ``.

A scene asked for twice is spawned once. Entities spawned by a scene carry nothing that marks them: the
`SceneSpawner` knows which entity each number became (`entity(scene, number)`). `spawned()` gives every entity the
scenes spawned in a stable order, scenes in the order they were asked for, each one's entities by number, whatever
order they were spawned in by reloads: the static world is baked in that order
([physics.md](physics.md#how-the-bake-works)). `numbered(scene)` gives one scene's entities with their numbers, in
the same order: the editor lists and frames them.

`despawn_scene(world, scene)` despawns a scene's entities and forgets it: the editor closes a scene this way before
opening another. Asked for again, it spawns anew.

### Adding and removing entities

The editor places, pastes and deletes entities in an open scene by number
([ADR 0069](../decisions/0069-prefabs-copied-and-numbers-never-reused.md)):

| Call | Does |
|---|---|
| `spawner.first_unused(scene)` | The lowest number none of the scene's entities ever had (in the file, spawned, despawned): the next new entity's; `None` until the scene is spawned |
| `spawn_scene_entity(&mut world, scene, number)` | Spawns an entity without components as the scene's entity `number`, which the next save writes; `None` if the scene is not spawned or the number is held by a living entity |
| `despawn_scene_entity(&mut world, scene, number)` | Despawns it; the next save leaves it out, and its number stays used |

A reload spawns the file's entities and despawns the others: the editor makes its unsaved changes again after one
([editor.md](../editor.md#undo-and-redo)).

### Entities as text

Prefabs and copied entities are text in the scene's form, read and written without a world:
`registry.read_entities(&text)` gives each entity's number and components as saved-form values (`EntityValues`), every
problem with its place; `registry.write_entities(&entities)` writes them as a scene file would, components by name;
`registry.values_of(&world, entity)` gives an entity's registered components as values.

### Editing components by name

Tools that do not know the components' types (the editor's inspector, [editor.md](../editor.md#inspector)) change
them through their saved form, as a tree of values, `SceneValue`, which follows `serde`'s data model: a struct keeps
its name and its fields' names in their declared order, an enum value its variant, a number its type. Written back
through `serde`, it is exactly the text the saved form gives.

| Call | Does |
|---|---|
| `registry.names()` | The registered components' names, in order |
| `registry.value(&world, entity, "PointLight")` | The component's saved form as a `SceneValue`, every field included; `None` if not held |
| `registry.blank("PointLight", BlankForm::Empty)` | What a new component starts from: zeros, `false`, empty texts and lists, `None`, an enum's first variant, and each field files may leave out at its default (a white tint, not a black one); refused if the form's checks refuse it. `BlankForm::Filled` holds one element per list and `Some` value: what a new list element starts from |
| `set_component(&mut world, entity, "PointLight", &value)` | Gives the entity the component made from `value`, as a scene file holding it would (its assets start loading); `ComponentProblem` if the name is unknown, the entity dead, or the value not of the form, the world then unchanged |
| `remove_component(&mut world, entity, "PointLight")` | Takes the component away |

`value.at(&[ValueStep::Field("color"), ValueStep::Field("red")])` reaches a value inside another (`Field`, `Element`
of a list or tuple, `Entry` of a map, `Inner` of an option or a newtype).

The blank value is found by deserializing the form from a deserializer that answers every request with a blank value;
the defaults, as in [Saving](#saving).

### Hot reload

In development builds, when a scene's file changes ([assets.md](assets.md#hot-reload)), its entities are updated
**in place, by number**, all or nothing again:

- an entity still in the file keeps its `Entity`, holds the registered components the file gives it (new values
  replace the old), and loses the registered components the file no longer gives it;
- an entity no longer in the file is despawned; a new number is spawned; an entity the game despawned is spawned
  again;
- components the registry does not know (added by gameplay) are left as they are.

`` scene `scenes/arena.scene.ron` reloaded: 1 spawned, 19 updated, 0 despawned ``. A file that is not RON keeps
the previous version of the scene ([assets.md](assets.md#hot-reload)); a file whose components cannot all be read
leaves the entities as they were:
`` cannot update scene `scenes/arena.scene.ron`: line 12, column 20: entity 3, `Sprite`: Unexpected field named `colour`…; its entities stay as they were ``.
A scene that could not spawn at first spawns once its file is fixed.

## Saving

`save_scene(&world, scene)` gives the text of the scene's file as its entities are now; the editor writes it to the
file on disk.

- Entities by number; those despawned are left out. `next_entity` when the last numbers were removed (see
  [Files](#files)).
- Each entity's registered components, by name; unregistered ones are not written.
- Fields in their declared order, those at their default value left out; four spaces of indentation; `\n` line
  endings. A field is at its default when the form, read again without it, gives it the same value: the writer
  tries each field of each component (nested ones included), through the component's own `Deserialize`, so that no
  form says which value is its default twice.
- Comments are not kept.

A file in that form, loaded and saved again, is **unchanged**: tests check it, the engine's components included.
Headings are rounded to a thousandth of a degree, so that a heading read from a file comes back as written.

Saving fails with `Error::SceneNotSpawned` for a scene the spawner has not spawned, and `Error::SaveScene` naming
the entity and the component when a component holds an asset made in code, which no file names.

## Errors

| Problem | When | Message |
|---|---|---|
| Not RON, not a scene | Loading | `` cannot load `scenes/arena.scene.ron`: line 4, column 9: Unexpected field named `entitites`… `` |
| An entity numbered twice | Loading | `line 9, column 9: entity 3 appears twice` |
| A component twice in an entity | Loading | ``line 6, column 13: the entity holds `Sprite` twice`` |
| An unknown component | Spawning | ``line 7, column 20: entity 3: no component is named `Sprit` (scene components: AnimatedSprite, Position, Sprite)`` |
| An invalid value | Spawning | ``line 8, column 17: entity 3, `Sprite`: Unexpected field named `colour`…`` |

## Profiling

| Name | Kind | Measures |
|---|---|---|
| `assets.scenes.spawn` | Zone | Spawning or updating the scenes due in the frame: reading their components and changing the world |
| `assets.scenes`, `assets.spawn_scenes` | Zones | The presentation systems ([ecs.md](ecs.md#profiling)) |

Compiled with the `profiling` feature only ([profiling.md](profiling.md)).

## Verification

- Unit tests: reading a file (entities by number, components as written with their place, names and comments,
  duplicates, text that is no scene); placing a component's error in the file; every unreadable component
  reported with its place while nothing spawns; spawning in increasing order, updating by number, an entity the
  game despawned spawned again. Values: every shape of `serde`'s data model written back as the form wrote it,
  reached by path; blank values (empty or filled, a form refusing its own); fields at their default left out at any
  depth, and taken by a blank value; components read, set and removed by name, a change that cannot be made leaving
  the world as it was. Numbers never reused (`next_entity` read); entities read and written as text.
- Integration tests (`fresnel_assets`, `tests/assets/scenes.rs`), with test components and assets on disk: a file
  loaded and saved again unchanged; a file written by hand saved in the engine's form; all or nothing; despawned
  entities and unregistered components left out of the save; an asset made in code refused; a scene asked for
  twice spawned once; a despawned scene leaving the world and spawning again; one scene's entities by number;
  entities added and removed by number, saved with `next_entity`, never sharing a number. With `dev`: a reload updating entities in place (kept, changed, removed, despawned,
  spawned, gameplay components untouched), a reload that cannot be read changing nothing, a scene spawning once
  fixed, a scene whose file failed to load spawning once it loads.
- `fresnel_render`: the engine's components (`Position`, `Sprite` with every field, `AnimatedSprite` with a heading
  that does not survive radians unrounded) loaded and saved again unchanged, through the renderer's systems.
- Demo: the sprite demo's arena is a scene (`cargo run -p fresnel_platform --example sprites --features
  profiling,dev --release`): edit `examples/sprites/content/scenes/arena.scene.ron` while it runs.

## Not covered yet

- The cooked binary format of release builds ([ADR 0010](../decisions/0010-scene-format.md)): before the first
  shipped game.
- Prefabs placed as instances that follow their file, scenes spawned several times, references between entities (a
  parent, a door's key): with the features that need them; the numbers are their base. Placed prefabs are copies
  ([ADR 0069](../decisions/0069-prefabs-copied-and-numbers-never-reused.md)).
- A derive macro writing the saved forms: if their boilerplate grows.
