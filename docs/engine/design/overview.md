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

## Technical choices

### Language and scripting

- The engine and the games are written in Rust.
- Lua scripting is optional, for high-level logic that benefits from hot reload: dialogues, quests, level scripts, events, and later modding.
- Heavy systems always stay in Rust.

### Job system

Home-made, lock-free, with work stealing. Every module that runs work in parallel uses it.

### ECS

- Home-made, with Structure of Arrays storage in contiguous arrays.
- Designed from the start for a fixed tick, and for snapshotting, restoring and serialising its state, which networking, saves and the editor need.

### Window and input

- SDL3 for the window and the input.
- Keyboard and mouse, and PlayStation and Xbox controllers natively, so that controllers work in the editor without Steam.
- When the game is launched from Steam, Steam Input layers on top.

### Math

[`glam`](https://crates.io/crates/glam): vectors and matrices, SIMD-optimised, widely used by Rust game engines.

### Isometric projection

Isometric is a projection only. The simulation runs in world space, and the projection is applied when drawing.

### Rendering

- Rendering uses wgpu.
- Two kinds of sprites:
  - pixel art, scaled by integer factors only, pixel-perfect;
  - HD sprites, filtered.
- Sprites are placed on a grid or freely.
- Sprites can have normal maps.
- Opaque pixels use a depth buffer:
  - the depth is computed from the world position of the sprite;
  - HD sprites can add a per-pixel depth map.
- Semi-transparent pixels are sorted back to front and drawn in a separate pass.

### Lighting

Dynamic lights and dynamic shadows, using the normal maps and the depth.

### Assets

Sprites are pre-rendered from 3D models. One render can give the colour, the normal map and the depth map of a sprite at the same time, which feeds the lighting and the depth buffer. The tool that makes these renders is not chosen yet (see [Open questions](#open-questions)).

### Physics

- Home-made, 2.5D.
- 2D collisions on the ground plane, plus a height `z` per entity for jumps, floors and bridges.

### Networking

- Authoritative client-server: a dedicated server, or a listen server hosted by a player.
- Client-side prediction and reconciliation.
- Transport: Steam Networking Sockets.

### Tools

- An engine editor built with egui. egui is used by the editor only, never in games.
- A real UI editor for the in-game UI. The in-game UI has its own runtime UI system.
- A localisation tool in the editor, to manage the texts of the games and their translations.
- The interface of the editor is itself localised, with Fluent, like the games.

### Profiling

[Tracy](https://github.com/wolfpld/tracy), which shows the work of every thread and of the GPU.

### Localisation

[Fluent](https://projectfluent.org/), which handles grammatical features such as plurals and genders. It localises both the games and the editor.

### Performance

Data-oriented design: the engine avoids cache misses and branch mispredictions. The rules are in [`rust.md`](../../../.github/conventions/rust.md).

## Modules

Each module is one crate of the Cargo workspace, in `crates/` (see [`rust.md`](../../../.github/conventions/rust.md)). `fresnel_math` and `fresnel_profile` depend on no other crate of the engine, and every other crate may depend on them: the table lists only the other dependencies, without their `fresnel_` prefix.

| Crate               | Role                                                                                                                                                  | Depends on                     |
|---------------------|-------------------------------------------------------------------------------------------------------------------------------------------------------|--------------------------------|
| `fresnel_math`      | World space types on top of `glam`, and the isometric projection                                                                                      |                                |
| `fresnel_profile`   | Instrumentation of the engine for Tracy                                                                                                               |                                |
| `fresnel_jobs`      | Lock-free, work-stealing job system                                                                                                                   |                                |
| `fresnel_ecs`       | Structure of Arrays ECS, scheduler that runs the systems one tick at a time, snapshot, restore and serialisation of its state                         | `jobs`                         |
| `fresnel_platform`  | Window and input through SDL3: keyboard, mouse, PlayStation and Xbox controllers                                                                      |                                |
| `fresnel_assets`    | Asset pipeline: import, loading, hot reload                                                                                                           | `jobs`                         |
| `fresnel_render`    | wgpu renderer: pixel art and HD sprites, depth buffer, transparency pass, normal maps, dynamic lights and shadows                                     | `platform`, `assets`, `ecs`    |
| `fresnel_physics`   | 2.5D physics: collisions on the ground plane, height `z`                                                                                              | `ecs`                          |
| `fresnel_anim`      | Sprite animation                                                                                                                                      | `ecs`, `assets`, `render`      |
| `fresnel_particles` | Particles                                                                                                                                             | `ecs`, `render`, `jobs`        |
| `fresnel_audio`     | Audio playback and mixing                                                                                                                             | `ecs`, `assets`                |
| `fresnel_steam`     | Steamworks: Steam Networking Sockets, achievements, Steam Cloud, Steam Input                                                                          | `platform`                     |
| `fresnel_net`       | Authoritative client-server, client-side prediction and reconciliation                                                                                | `ecs`, `physics`, `steam`      |
| `fresnel_script`    | Optional Lua scripting                                                                                                                                | `ecs`, `assets`                |
| `fresnel_ui`        | Runtime UI of the games, text rendering included                                                                                                      | `render`, `platform`, `assets` |
| `fresnel_save`      | Save files of the game state, written with the serialisation of the ECS, synced to Steam Cloud                                                        | `ecs`, `steam`                 |
| `fresnel_locale`    | Localisation with Fluent, for the games and the editor                                                                                                | `assets`                       |
| `fresnel_path`      | Pathfinding, optional, built when a game needs it                                                                                                     | `ecs`, `physics`               |
| `fresnel_engine`    | The crate games depend on: game loop that drives the ticks at a fixed rate and interpolates rendering between them, and the public API of the modules | every runtime crate            |
| `fresnel_editor`    | Engine editor built with egui, UI editor and localisation tool included, its interface localised. Never shipped in a game                             | `engine`                       |

## Roadmap

The modules are built in the order of the phases below. Each phase ends with something that runs. The `fresnel_engine` crate is created in phase 2 and grows with each module that follows.

| Phase | Name               | Modules                                                                                                       | Done when                                                                            |
|-------|--------------------|---------------------------------------------------------------------------------------------------------------|--------------------------------------------------------------------------------------|
| 1     | Foundations        | `fresnel_math`, `fresnel_profile`, `fresnel_jobs`, `fresnel_ecs`                                              | Systems run in parallel on the ECS one tick at a time, profiled                      |
| 2     | First image        | `fresnel_platform`, `fresnel_assets`, `fresnel_render` (sprites, depth, transparency), `fresnel_engine`       | A sprite moves on an isometric grid, driven by the input                             |
| 3     | Gameplay           | `fresnel_physics`, `fresnel_anim`, `fresnel_audio`                                                            | An animated character walks, jumps and collides, with sound                          |
| 4     | Networking         | `fresnel_steam` (Steam Networking Sockets), `fresnel_net`                                                     | Two players move in the same world, with prediction                                  |
| 5     | Advanced rendering | `fresnel_render` (normal maps, lights, shadows), `fresnel_particles`                                          | A scene is lit by dynamic lights casting shadows, with particles                     |
| 6     | Content and tools  | `fresnel_script`, `fresnel_ui`, `fresnel_locale`, `fresnel_editor` (UI editor and localisation tool included) | A level, its UI and its texts in several languages are made in the editor and played |
| 7     | Game services      | `fresnel_save`, `fresnel_steam` (achievements, Steam Cloud, Steam Input), `fresnel_path` when a game needs it | A game saves, syncs to Steam Cloud and unlocks achievements                          |

Networking comes early because the first game is multiplayer, and because it constrains the fixed tick and the snapshots of the ECS.

## Open questions

| Question                                                                                    | Needed by                         | Leads                                                                                                                                                                                     |
|---------------------------------------------------------------------------------------------|-----------------------------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| What is the rate of the fixed tick?                                                         | `fresnel_engine`                  |                                                                                                                                                                                           |
| Which serialisation format, for the network, the saves and the levels?                      | `fresnel_ecs`                     | A compact binary format for the network and the saves, a text format for the levels edited in the editor                                                                                  |
| Must the simulation give the same results on every machine (floating point or fixed point)? | `fresnel_math`, `fresnel_physics` | Reconciliation only needs each client to replay its own inputs the same way; the same results on every machine are needed only for lockstep or replays. Fixed point would rule out `glam` |
| Which tool renders the sprites, their normal maps and their depth maps from the 3D models?  | `fresnel_assets`                  | A Blender script, or a tool of the engine that renders the models itself                                                                                                                  |
| Which audio library?                                                                        | `fresnel_audio`                   | [`kira`](https://crates.io/crates/kira), made for games: mixing, tweens, spatial sound                                                                                                    |
| Which shadow technique?                                                                     | `fresnel_render`                  | Screen-space shadows, ray-marched through the depth buffer                                                                                                                                |
| Can the games be played over the network without Steam during development?                  | `fresnel_net`                     | [GameNetworkingSockets](https://github.com/ValveSoftware/GameNetworkingSockets), the open source version of Steam Networking Sockets                                                      |
| Which version of Lua, and which binding?                                                    | `fresnel_script`                  | Lua 5.4, LuaJIT or Luau, through [`mlua`](https://crates.io/crates/mlua)                                                                                                                  |
| Which pathfinding algorithm?                                                                | `fresnel_path`                    | Chosen per game: A* on the grid, or flow fields for many units                                                                                                                            |
