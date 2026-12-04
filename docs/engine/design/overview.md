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

Games aim for the Steam Deck Verified rating: text readable on the 1280×800 screen of the Steam Deck, the on-screen keyboard shown when a text is typed, and the whole game playable with a controller.

## Technical choices

### Language and scripting

- The engine and the games are written in Rust.
- The Rust code of a game can be hot reloaded during development, without restarting the game.
- Lua scripting is optional, for high-level logic that benefits from hot reload: dialogues, quests, level scripts, events, and later modding.
- Heavy systems always stay in Rust.

### Job system

Home-made, lock-free, with work stealing. Every module that runs work in parallel uses it.

### ECS

- Home-made, with Structure of Arrays storage in contiguous arrays.
- Designed from the start for a fixed tick, and for snapshotting, restoring and serialising its state, which networking, saves and the editor need.

### Scenes

A level is a scene: a set of entities built by composition of components. A scene is saved and loaded with the serialisation of the ECS, and is made in the editor.

### Window and input

- SDL3 for the window and the devices.
- Keyboard and mouse, and PlayStation and Xbox controllers natively, so that controllers work in the editor without Steam.
- The game reads actions, such as "jump" or "attack", rather than keys and buttons. The player can rebind them.
- When the game is launched from Steam, Steam Input layers on top.

### Math

[`glam`](https://crates.io/crates/glam): vectors and matrices, SIMD-optimised, widely used by Rust game engines.

### Isometric projection

Isometric is a projection only. The simulation runs in world space, and the projection is applied when drawing.

### Camera

The camera of a game belongs to the game: the engine draws what the game's camera sees. The engine provides only the camera of the editor.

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
- A spatial partition finds quickly what is near a point or inside an area. Physics, rendering (to draw only what is on screen) and networking (to send each player what concerns them) share it.

### Networking

- Authoritative client-server: a dedicated server, or a listen server hosted by a player.
- Client-side prediction and reconciliation.
- Lag compensation: the server checks a hit against the world as the player saw it when acting.
- Transport: Steam Networking Sockets. Players meet through Steam lobbies and matchmaking.
- A dedicated server runs headless: `fresnel_engine` builds without the crates that read devices, draw or play sound: `fresnel_platform`, `fresnel_input`, `fresnel_render`, `fresnel_anim`, `fresnel_particles`, `fresnel_audio`, `fresnel_ui` and `fresnel_debug`. The crates of the simulation never depend on them.

### Steam

Steamworks gives the networking, the lobbies, the achievements, Steam Cloud, Steam Input, the on-screen keyboard and Rich Presence. Games work with the Steam overlay. Builds are uploaded to Steam with SteamPipe.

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

### Profiling

[Tracy](https://github.com/wolfpld/tracy), which shows the work of every thread and of the GPU.

### Localisation

[Fluent](https://projectfluent.org/), which handles grammatical features such as plurals and genders. It localises both the games and the editor.

### Performance

Data-oriented design: the engine avoids cache misses and branch mispredictions. The rules are in [`rust.md`](../../../.github/conventions/rust.md).

## Modules

Each module is one crate of the Cargo workspace, in `crates/` (see [`rust.md`](../../../.github/conventions/rust.md)). `fresnel_math`, `fresnel_profile` and `fresnel_log` depend on no other crate of the engine, and every other crate may depend on them: the table lists only the other dependencies, without their `fresnel_` prefix.

| Crate               | Role                                                                                                                                                                                                                     | Depends on                             |
|---------------------|--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|----------------------------------------|
| `fresnel_math`      | World space types on top of `glam`, and the isometric projection                                                                                                                                                         |                                        |
| `fresnel_profile`   | Instrumentation of the engine for Tracy                                                                                                                                                                                  |                                        |
| `fresnel_log`       | Logs written to a file, and crash reports                                                                                                                                                                                |                                        |
| `fresnel_jobs`      | Lock-free, work-stealing job system                                                                                                                                                                                      |                                        |
| `fresnel_ecs`       | Structure of Arrays ECS, scheduler that runs the systems one tick at a time, snapshot, restore and serialisation of its state                                                                                            | `jobs`                                 |
| `fresnel_platform`  | Window and devices through SDL3: keyboard, mouse, PlayStation and Xbox controllers                                                                                                                                       |                                        |
| `fresnel_input`     | Actions and their bindings, rebinding by the player, Steam Input on top                                                                                                                                                  | `platform`, `steam`                    |
| `fresnel_assets`    | Asset pipeline: import, loading, hot reload                                                                                                                                                                              | `jobs`                                 |
| `fresnel_render`    | wgpu renderer: pixel art and HD sprites, depth buffer, transparency pass, normal maps, dynamic lights and shadows                                                                                                        | `platform`, `assets`, `ecs`, `spatial` |
| `fresnel_scene`     | Scenes and reusable groups of entities, saved and loaded with the serialisation of the ECS                                                                                                                               | `ecs`, `assets`                        |
| `fresnel_spatial`   | Spatial partition: what is near a point or inside an area                                                                                                                                                                | `ecs`                                  |
| `fresnel_physics`   | 2.5D physics: collisions on the ground plane, height `z`                                                                                                                                                                 | `ecs`, `spatial`                       |
| `fresnel_anim`      | Sprite animation                                                                                                                                                                                                         | `ecs`, `assets`, `render`              |
| `fresnel_particles` | Particles                                                                                                                                                                                                                | `ecs`, `render`, `jobs`                |
| `fresnel_audio`     | Audio playback and mixing                                                                                                                                                                                                | `ecs`, `assets`                        |
| `fresnel_steam`     | Steamworks: Steam Networking Sockets, lobbies and matchmaking, achievements, Steam Cloud, Steam Input, on-screen keyboard, Rich Presence                                                                                 |                                        |
| `fresnel_net`       | Authoritative client-server, client-side prediction and reconciliation, lag compensation, what each player receives                                                                                                      | `ecs`, `physics`, `spatial`, `steam`   |
| `fresnel_debug`     | Debug drawing, in-game console and on-screen statistics, during development only                                                                                                                                         | `render`, `input`, `ui`                |
| `fresnel_script`    | Optional Lua scripting                                                                                                                                                                                                   | `ecs`, `assets`                        |
| `fresnel_ui`        | Runtime UI of the games, text rendering included, usable with a controller                                                                                                                                               | `render`, `input`, `assets`            |
| `fresnel_locale`    | Localisation with Fluent, for the games and the editor                                                                                                                                                                   | `assets`                               |
| `fresnel_save`      | Save files of the game state, written with the serialisation of the ECS, synced to Steam Cloud                                                                                                                           | `ecs`, `steam`                         |
| `fresnel_settings`  | Player settings: graphics, audio and controls, saved on the player's machine                                                                                                                                             | `input`, `save`                        |
| `fresnel_path`      | Pathfinding, optional, built when a game needs it                                                                                                                                                                        | `ecs`, `physics`, `spatial`            |
| `fresnel_engine`    | The crate games depend on: game loop that drives the ticks at a fixed rate and interpolates rendering between them, hot reload of the game code, headless build for dedicated servers, and the public API of the modules | every runtime crate                    |
| `fresnel_editor`    | Engine editor built with egui: its own camera, scenes, UI editor and localisation tool, its interface localised. Never shipped in a game                                                                                 | `engine`                               |

## Roadmap

The modules are built in the order of the phases below. Each phase ends with something that runs. The `fresnel_engine` crate is created in phase 2 and grows with each module that follows. A crate built over two phases gains the dependency its second part needs in that phase: `fresnel_render` depends on `fresnel_spatial` from phase 3, `fresnel_debug` on `fresnel_ui` from phase 6, and `fresnel_input` on `fresnel_steam` from phase 7.

| Phase | Name               | Modules                                                                                                                                                                                | Done when                                                                                                                               |
|-------|--------------------|----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|-----------------------------------------------------------------------------------------------------------------------------------------|
| 1     | Foundations        | `fresnel_math`, `fresnel_profile`, `fresnel_log`, `fresnel_jobs`, `fresnel_ecs`                                                                                                        | Systems run in parallel on the ECS one tick at a time, profiled and logged                                                              |
| 2     | First image        | `fresnel_platform`, `fresnel_input` (actions, bindings), `fresnel_assets`, `fresnel_render` (sprites, depth, transparency), `fresnel_engine`                                           | A sprite moves on an isometric grid, driven by actions                                                                                  |
| 3     | Gameplay           | `fresnel_scene`, `fresnel_spatial`, `fresnel_physics`, `fresnel_anim`, `fresnel_audio`, `fresnel_debug` (debug drawing)                                                                | An animated character walks, jumps and collides in a scene loaded from a file, with sound                                               |
| 4     | Networking         | `fresnel_steam` (Steam Networking Sockets, lobbies, matchmaking), `fresnel_net`, headless build of `fresnel_engine`                                                                    | Two players join through a Steam lobby and move in the same world, with prediction, on a listen server and on a dedicated server        |
| 5     | Advanced rendering | `fresnel_render` (normal maps, lights, shadows), `fresnel_particles`                                                                                                                   | A scene is lit by dynamic lights casting shadows, with particles                                                                        |
| 6     | Content and tools  | `fresnel_script`, `fresnel_ui`, `fresnel_locale`, `fresnel_debug` (console, statistics), `fresnel_editor` (UI editor and localisation tool included), hot reload of the game code      | A level, its UI and its texts in several languages are made in the editor and played, and the game code reloads without a restart       |
| 7     | Game services      | `fresnel_save`, `fresnel_settings`, `fresnel_input` (Steam Input), `fresnel_steam` (achievements, Steam Cloud, on-screen keyboard, Rich Presence), `fresnel_path` when a game needs it | A game saves and syncs to Steam Cloud, keeps the player's settings, unlocks achievements and meets the Steam Deck Verified requirements |

Networking comes early because the first game is multiplayer, and because it constrains the fixed tick and the snapshots of the ECS.

## Open questions

| Question                                                                                                           | Needed by                         | Leads                                                                                                                                                                                     |
|--------------------------------------------------------------------------------------------------------------------|-----------------------------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| What is the rate of the fixed tick?                                                                                | `fresnel_engine`                  |                                                                                                                                                                                           |
| Which serialisation format, for the network, the saves and the scenes?                                             | `fresnel_ecs`                     | A compact binary format for the network and the saves, a text format for the scenes edited in the editor                                                                                  |
| Must the simulation give the same results on every machine (floating point or fixed point)?                        | `fresnel_math`, `fresnel_physics` | Reconciliation only needs each client to replay its own inputs the same way; the same results on every machine are needed only for lockstep or replays. Fixed point would rule out `glam` |
| What is the reference resolution of pixel art, and what is shown when the screen is not an integer multiple of it? | `fresnel_render`                  | 640×360 scales ×3 to 1920×1080 and ×2 to 1280×720; on the 1280×800 Steam Deck, either black bars or a slightly larger view of the world                                                   |
| How are tiles stored in a scene, and are large worlds split into chunks?                                           | `fresnel_scene`                   | One entity per tile, or a dedicated tile map next to the entities                                                                                                                         |
| Which tool renders the sprites, their normal maps and their depth maps from the 3D models?                         | `fresnel_assets`                  | A Blender script, or a tool of the engine that renders the models itself                                                                                                                  |
| Which audio library?                                                                                               | `fresnel_audio`                   | [`kira`](https://crates.io/crates/kira), made for games: mixing, tweens, spatial sound                                                                                                    |
| Which logging library, and where do crash reports go?                                                              | `fresnel_log`                     | [`tracing`](https://crates.io/crates/tracing), which can also feed Tracy; crash reports kept in a local file, or sent to a crash reporting service                                        |
| Which shadow technique?                                                                                            | `fresnel_render`                  | Screen-space shadows, ray-marched through the depth buffer                                                                                                                                |
| How does the server choose what each player receives, to save bandwidth?                                           | `fresnel_net`                     | Only the entities near the player, found with `fresnel_spatial`, the closest ones updated more often                                                                                      |
| Can the games be played over the network without Steam during development?                                         | `fresnel_net`                     | [GameNetworkingSockets](https://github.com/ValveSoftware/GameNetworkingSockets), the open source version of Steam Networking Sockets                                                      |
| What happens when a game is updated: clients and servers of different versions, saves of an older version?         | `fresnel_net`, `fresnel_save`     | A protocol version checked when a player connects; a version number in each save, with a migration step for each older version                                                            |
| How is the game code hot reloaded?                                                                                 | `fresnel_engine`                  | The game code built as a dynamic library that the engine reloads, or a tool that patches the running game                                                                                 |
| Which version of Lua, and which binding?                                                                           | `fresnel_script`                  | Lua 5.4, LuaJIT or Luau, through [`mlua`](https://crates.io/crates/mlua)                                                                                                                  |
| Which pathfinding algorithm?                                                                                       | `fresnel_path`                    | Chosen per game: A* on the grid, or flow fields for many units                                                                                                                            |
