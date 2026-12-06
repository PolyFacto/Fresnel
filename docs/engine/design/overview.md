# Engine overview

This document records what the Fresnel engine is and how it is built: its vision, its targets, the technical choices already made, its modules and their dependencies, and the roadmap that orders them. Every issue about a module of the engine refers to it. The questions not decided yet are listed at the end, with the module that needs the answer.

## Vision

Fresnel is a 2D isometric game engine, used to make games released on Steam. The first game made with it is multiplayer.

Games are written in Rust and use Fresnel as a library. They are written mostly with an AI: the API of the engine is explicit and documented, and its rules are enforced by tools wherever possible (see [`rust.md`](../../../.github/conventions/rust.md)).

## Targets

| Platform | Details                              |
|----------|--------------------------------------|
| Windows  | x64                                  |
| Linux    | X11 and Wayland, Steam Deck included |

Games aim for the Steam Deck Verified rating.

## Technical choices

### Language and scripting

- The engine and the games are written in Rust.
- The Rust code of a game can be hot reloaded during development, without restarting the game.
- Lua scripting is optional, for high-level logic that benefits from hot reload: dialogues, quests, level scripts, events, and later modding. The dialect is [Luau](https://luau.org/), through [`mlua`](https://crates.io/crates/mlua).
- Heavy systems always stay in Rust.

### Job system

Home-made, lock-free, with work stealing. Every module that runs work in parallel uses it.

### ECS

- Home-made, with Structure of Arrays storage in contiguous arrays.
- Storage by archetype: the entities that have the same set of components share a table, which stores each component in its own contiguous array.
- Designed from the start for a fixed tick, and for snapshotting, restoring and serialising its state, which networking, saves and the editor need.
- The fixed tick runs at 60 Hz.
- Systems run in two schedules: the tick schedule, once per fixed tick, holds the simulation (gameplay, physics, networking); the frame schedule, once per frame, holds the presentation (animation, particles, camera). The systems of a schedule that do not access the same data run in parallel on the job system.
- The state is serialised in a compact binary format for the network and the saves, and in a text format for the scenes, which are easier to read and to compare in Git. The types implement the traits of [`serde`](https://crates.io/crates/serde); the binary format is [`postcard`](https://crates.io/crates/postcard), the text format [RON](https://github.com/ron-rs/ron). Each serialised type has a stable name, which the formats use instead of its Rust path.
- The simulation does not need to give the same results on every machine: the server has authority, and each client only replays its own inputs. It uses floating point numbers.

### Scenes

A level is a scene: a set of entities built by composition of components. A scene is saved and loaded with the serialisation of the ECS, and is made in the editor. A scene can include reusable groups of entities, each placed where it is included.

### Window and input

- SDL3 for the window and the devices, through the [`sdl3`](https://crates.io/crates/sdl3) crate. SDL3 is built from its sources and linked statically: every machine runs the same version, and nothing is shipped next to the game.
- Keyboard and mouse, and PlayStation and Xbox controllers natively, so that controllers work in the editor without Steam.
- The game reads actions, such as "jump" or "attack", rather than keys and buttons. The player can rebind them.
- Actions are read once per frame by the presentation, and sampled once per fixed tick by the simulation. A press between two ticks is kept until the next sample, so that it is never lost, and the sample of each tick is what networking sends.
- When the game is launched from Steam, Steam Input layers on top.

### Math

[`glam`](https://crates.io/crates/glam): vectors and matrices, SIMD-optimised, widely used by Rust game engines.

### Isometric projection

Isometric is a projection only. The simulation runs in world space, and the projection is applied when drawing.

- In world space, `x` and `y` lie on the ground plane and `z` is the height above it. One unit is the side of one tile.
- Each game sets the size of a tile on the screen, in pixels, and how many pixels one unit of height raises a point.
- On the screen, `+x` goes down and to the right, `+y` down and to the left, and `+z` up. The depth grows towards the camera, with `x + y` and with `z`: of two points on the same pixel, the one with the greater depth is in front.

### Camera

The engine provides a camera component, as in any engine: a game creates a camera entity and moves it, for example to follow the player. The editor has its own camera.

### Rendering

- Rendering uses wgpu.
- Sprites are HD and filtered. The engine has no pixel art.
- Each game sets its reference resolution, 1920×1080 by default, the screen size its art is made for. It is scaled by the largest factor that fits the screen, and the remaining pixels show more of the world instead of black bars, for example on the 1280×800 screen of the Steam Deck.
- Sprites are placed on a grid or freely.
- Sprites can have normal maps, and ORM maps that describe their material: ambient occlusion, roughness and metallic, packed in the red, green and blue channels of one texture, as in glTF.
- The scene is rendered in HDR, then tonemapped to the screen (see [Post-processing](#post-processing)).
- Opaque pixels use a depth buffer. The depth of each pixel is computed from the world position of the sprite and its orientation:
  - a flat sprite, such as a floor, gives each pixel the depth of the point under it on the plane of the sprite, at the height of the sprite;
  - an upright sprite, such as a character or a wall, gives each pixel a depth that grows with its height above the anchor of the sprite. Sprites are upright by default;
  - HD sprites can add a per-pixel depth map to this depth.
- Semi-transparent pixels are sorted back to front and drawn in a separate pass. They are lit with the same model as opaque pixels.

### Lighting

- Dynamic lights and dynamic shadows, using the normal maps, the ORM maps and the depth. The dynamic lights are entities placed in the world, of the kinds of glTF, Unity, Unreal and Godot: point lights, spots and directional lights.
- The lighting uses the metallic-roughness PBR model, as glTF, Unreal and Unity do. A sprite without an ORM map gets default values: no occlusion, rough, not metallic.
- Each scene has an ambient light, which metallic surfaces reflect, so that they do not look black away from the dynamic lights. The ambient occlusion darkens only the ambient light, not the dynamic lights.
- Shadows are computed in screen space: from each pixel, a ray steps towards the light through the depth buffer, and the pixel is in shadow if something closer to the light is met on the way. Only what is on screen casts shadows.
- Smooth and metallic surfaces reflect what is around them with screen-space reflections, as in Unreal and Unity: from each pixel, a ray reflected by its normal steps through the depth buffer, and the pixel reflects what the ray meets.
- The roughness of the ORM map blurs the reflection, and the metallic-roughness PBR model weighs it, as for the ambient light.
- Only what is on screen is reflected: where the ray leaves the screen or meets nothing, the pixel falls back on the reflection of the ambient light.
- Planar reflections, for water or mirrors, are not part of the design: they can be added later if a game needs them.

### Post-processing

- Post-processing effects run after the lighting: bloom, exposure, colour grading and vignette to start with.
- Their settings come from post-processing volumes, as in Unity and Unreal: a global volume, and local volumes placed in the world with a shape, a priority and a blend distance.
- Each frame, the settings of the volumes that contain the ground point at the centre of the camera are blended together.
- A volume is an ECS component, found through `fresnel_spatial`, saved in the scenes and placed in the editor.

### Assets

Sprites are pre-rendered from 3D models. One render can give the colour, the normal map, the depth map and the ORM map of a sprite at the same time, which feeds the lighting and the depth buffer. The tool that makes these renders is not chosen yet (see [Open questions](#open-questions)).

### Physics

- Home-made, 2.5D.
- 2D collisions on the ground plane, plus a height `z` per entity for jumps, floors and bridges.
- A spatial partition finds quickly what is near a point or inside an area. Physics, rendering and networking share it.

### Networking

- Authoritative client-server: a dedicated server, or a listen server hosted by a player.
- Client-side prediction and reconciliation.
- Lag compensation: the server checks a hit against the world as the player saw it when acting.
- Transport: Steam Networking Sockets. Players meet through Steam lobbies and matchmaking.
- During development, games can be played over the network without Steam, through [GameNetworkingSockets](https://github.com/ValveSoftware/GameNetworkingSockets), the open source version of the same library.
- A version number is checked when a player connects: a client and a server of different versions cannot play together.
- A dedicated server runs headless: `fresnel_engine` builds without the crates that read devices, draw or play sound: `fresnel_platform`, `fresnel_input`, `fresnel_render`, `fresnel_anim`, `fresnel_particles`, `fresnel_audio`, `fresnel_ui` and `fresnel_debug`. The crates of the simulation never depend on them.

### Steam

Steamworks gives the networking, the lobbies and matchmaking, the achievements, Steam Cloud and Steam Input.

### Tools

- An engine editor built with egui. egui is used by the editor only, never in games.
- A real UI editor for the in-game UI. The in-game UI has its own runtime UI system.
- A localisation tool in the editor, to manage the texts of the games and their translations.
- The interface of the editor is itself localised, with Fluent, like the games.
- Debug tools in the games during development: debug drawing (collisions, paths, areas), an in-game console and on-screen statistics.

### Logs and crash reports

The engine writes logs to a file, and makes a crash report when a game crashes.

### Player settings

Graphics, audio and controls (the action bindings) are set by the player and saved on their machine.

### Saves

Each save stores the version of the game that wrote it, so that a newer version can still load it.

### Audio

[`kira`](https://crates.io/crates/kira), made for games: mixing, tweens, spatial sound.

### Profiling

[Tracy](https://github.com/wolfpld/tracy), which shows the work of every thread and of the GPU.

### Localisation

[Fluent](https://projectfluent.org/), which handles grammatical features such as plurals and genders. It localises both the games and the editor.

### Performance

Data-oriented design: the engine avoids cache misses and branch mispredictions. The rules are in [`rust.md`](../../../.github/conventions/rust.md).

## Modules

Each module is one crate of the Cargo workspace, in `crates/` (see [`rust.md`](../../../.github/conventions/rust.md)). `fresnel_math`, `fresnel_profile` and `fresnel_log` depend on no other crate of the engine, and every other crate may depend on them: the table lists only the other dependencies, without their `fresnel_` prefix.

| Crate               | Role                                                                                                                                                                                                                             | Depends on                             |
|---------------------|----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|----------------------------------------|
| `fresnel_math`      | World space types on top of `glam`, and the isometric projection                                                                                                                                                                 |                                        |
| `fresnel_profile`   | Instrumentation of the engine for Tracy                                                                                                                                                                                          |                                        |
| `fresnel_log`       | Logs written to a file, and crash reports                                                                                                                                                                                        |                                        |
| `fresnel_jobs`      | Lock-free, work-stealing job system                                                                                                                                                                                              |                                        |
| `fresnel_ecs`       | Structure of Arrays ECS, scheduler that runs the systems one tick at a time, snapshot, restore and serialisation of its state                                                                                                    | `jobs`                                 |
| `fresnel_platform`  | Window and devices through SDL3: keyboard, mouse, PlayStation and Xbox controllers                                                                                                                                               |                                        |
| `fresnel_input`     | Actions and their bindings, rebinding by the player, Steam Input on top                                                                                                                                                          | `platform`, `steam`                    |
| `fresnel_assets`    | Asset pipeline: import, loading, hot reload                                                                                                                                                                                      | `jobs`, `ecs`                          |
| `fresnel_render`    | wgpu renderer: camera, sprites, depth buffer, transparency pass, normal maps, depth maps, ORM maps, PBR lighting, dynamic lights and shadows, screen-space reflections, HDR and tonemapping, post-processing effects and volumes | `platform`, `assets`, `ecs`, `spatial` |
| `fresnel_scene`     | Scenes and reusable groups of entities, saved and loaded with the serialisation of the ECS                                                                                                                                       | `ecs`, `assets`, `spatial`             |
| `fresnel_spatial`   | The position of the entities, and the spatial partition: what is near a point or inside an area                                                                                                                                  | `ecs`                                  |
| `fresnel_physics`   | 2.5D physics: collisions on the ground plane, height `z`                                                                                                                                                                         | `ecs`, `spatial`                       |
| `fresnel_anim`      | Sprite animation                                                                                                                                                                                                                 | `ecs`, `assets`, `render`              |
| `fresnel_particles` | Particles                                                                                                                                                                                                                        | `ecs`, `assets`, `render`, `jobs`      |
| `fresnel_audio`     | Audio playback and mixing                                                                                                                                                                                                        | `ecs`, `assets`, `spatial`             |
| `fresnel_steam`     | Steamworks: Steam Networking Sockets, lobbies and matchmaking, achievements, Steam Cloud, Steam Input                                                                                                                            |                                        |
| `fresnel_net`       | Authoritative client-server, client-side prediction and reconciliation, lag compensation                                                                                                                                         | `ecs`, `physics`, `spatial`, `steam`   |
| `fresnel_debug`     | Debug drawing, in-game console and on-screen statistics, during development only                                                                                                                                                 | `render`, `input`, `physics`, `ui`     |
| `fresnel_script`    | Optional Lua scripting                                                                                                                                                                                                           | `ecs`, `assets`                        |
| `fresnel_ui`        | Runtime UI of the games, text rendering included, usable with a controller                                                                                                                                                       | `render`, `input`, `assets`            |
| `fresnel_locale`    | Localisation with Fluent, for the games and the editor                                                                                                                                                                           | `assets`                               |
| `fresnel_save`      | Save files of the game state, written with the serialisation of the ECS, synced to Steam Cloud                                                                                                                                   | `ecs`, `steam`                         |
| `fresnel_settings`  | Player settings: graphics, audio and controls, saved on the player's machine                                                                                                                                                     | `input`, `save`                        |
| `fresnel_path`      | Pathfinding, optional, built when a game needs it                                                                                                                                                                                | `ecs`, `physics`, `spatial`            |
| `fresnel_engine`    | The crate games depend on: game loop that drives the ticks at a fixed rate and interpolates rendering between them, hot reload of the game code, headless build for dedicated servers, and the public API of the modules         | every runtime crate                    |
| `fresnel_editor`    | Engine editor built with egui: its own camera, scenes, UI editor and localisation tool, its interface localised. Never shipped in a game                                                                                         | `engine`                               |

## Roadmap

The modules are built in the order of the phases below. Each phase ends with something that runs. The `fresnel_engine` crate is created in phase 2 and grows with each module that follows. A crate built over two phases gains the dependency its second part needs in that phase: `fresnel_render` depends on `fresnel_spatial` from phase 3, `fresnel_debug` on `fresnel_ui` from phase 6, and `fresnel_input` on `fresnel_steam` from phase 7.

| Phase | Name               | Modules                                                                                                                                                                               | Done when                                                                                                                                        |
|-------|--------------------|---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|--------------------------------------------------------------------------------------------------------------------------------------------------|
| 1     | Foundations        | `fresnel_math`, `fresnel_profile`, `fresnel_log`, `fresnel_jobs`, `fresnel_ecs`                                                                                                       | Systems run in parallel on the ECS one tick at a time, profiled and logged                                                                       |
| 2     | First image        | `fresnel_platform`, `fresnel_input` (actions, bindings), `fresnel_assets`, `fresnel_render` (sprites, depth, sprite orientation, transparency), `fresnel_engine`                      | A sprite moves on an isometric grid, driven by actions                                                                                           |
| 3     | Gameplay           | `fresnel_scene`, `fresnel_spatial`, `fresnel_physics`, `fresnel_anim`, `fresnel_audio`, `fresnel_debug` (debug drawing)                                                               | An animated character walks, jumps and collides in a scene loaded from a file, with sound                                                        |
| 4     | Advanced rendering | `fresnel_render` (normal maps, depth maps, ORM maps, PBR lights and shadows, screen-space reflections, HDR and tonemapping, post-processing effects and volumes), `fresnel_particles` | A scene is lit by dynamic lights casting shadows on PBR materials, with screen-space reflections, post-processed through volumes, with particles |
| 5     | Networking         | `fresnel_steam` (Steam Networking Sockets, lobbies, matchmaking), `fresnel_net`, headless build of `fresnel_engine`                                                                   | Two players join through a Steam lobby and move in the same world, with prediction, on a listen server and on a dedicated server                 |
| 6     | Content and tools  | `fresnel_script`, `fresnel_ui`, `fresnel_locale`, `fresnel_debug` (console, statistics), `fresnel_editor` (UI editor and localisation tool included), hot reload of the game code     | A level, its UI and its texts in several languages are made in the editor and played, and the game code reloads without a restart                |
| 7     | Game services      | `fresnel_save`, `fresnel_settings`, `fresnel_input` (Steam Input), `fresnel_steam` (achievements, Steam Cloud), `fresnel_path` when a game needs it                                   | A game saves and syncs to Steam Cloud, keeps the player's settings, unlocks achievements and meets the Steam Deck Verified requirements          |

Advanced rendering comes before networking: it only touches the presentation, which a dedicated server never builds, so it neither depends on networking nor constrains it. Networking comes right after, because the first game is multiplayer, and because it constrains the fixed tick and the snapshots of the ECS.

## Open questions

| Question                                                                                                   | Needed by        | Leads                                                                    |
|------------------------------------------------------------------------------------------------------------|------------------|--------------------------------------------------------------------------|
| Which tool renders the sprites, their normal maps, their depth maps and their ORM maps from the 3D models? | `fresnel_assets` | A Blender script, or a tool of the engine that renders the models itself |
