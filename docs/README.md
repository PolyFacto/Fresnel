# Fresnel documentation

| Document | Content |
|---|---|
| [vision.md](vision.md) | Studio, goals, target games |
| [roadmap.md](roadmap.md) | Engine milestones |
| [architecture/overview.md](architecture/overview.md) | Engine overview: crates, ECS, job system, physics |
| [architecture/logging.md](architecture/logging.md) | Engine logging: macros, filtering, outputs |
| [architecture/profiling.md](architecture/profiling.md) | CPU profiling zones and per-frame counters |
| [architecture/jobs.md](architecture/jobs.md) | Job system: lock-free work stealing, scoped jobs, task graphs, parallel sort |
| [architecture/ecs.md](architecture/ecs.md) | ECS: generational entities, archetype tables, queries, systems and their parallel schedule |
| [architecture/app.md](architecture/app.md) | Application loop: fixed timestep, positions and interpolation, headless runs, input schedule and commands, random streams |
| [architecture/platform.md](architecture/platform.md) | Platform: the window, its events, the windowed runner |
| [architecture/physics.md](architecture/physics.md) | Physics: spatial grid broadphase, rebuilt in parallel; collisions v1 design and determinism rules |
| [performance.md](performance.md) | Stress scene and reference measurements (baseline per milestone) |
| [architecture/rendering.md](architecture/rendering.md) | Rendering pipeline: camera, batched sprites, G-buffer, PBR, deferred, shadows, reflections, GI, post-processing |
| [architecture/volumes.md](architecture/volumes.md) | Generic volume system (post-processing, fog, audio, triggers) |
| [architecture/scripting.md](architecture/scripting.md) | Luau scripting: scripts from the content in a sandbox, errors with their line, endless loops stopped, hot reload keeping their state |
| [architecture/audio.md](architecture/audio.md) | Audio: output device, mixer and buses as data, voices, streamed music, spatial audio |
| [architecture/input.md](architecture/input.md) | Actions and rebindable bindings, keyboard, mouse and gamepads, presses seen once at any frame rate |
| [architecture/assets.md](architecture/assets.md) | Assets: layered virtual file system for mods, paths with one spelling and exact case on every platform |
| [architecture/scenes.md](architecture/scenes.md) | Scenes: RON files of numbered entities and named components, spawned all or nothing, saved deterministically, updated in place on reload |
| [editor.md](editor.md) | Level editor, isometric gizmos, game UI editor |
| [asset-pipeline.md](asset-pipeline.md) | From Blender to the game: multi-layer rendering, atlases, compression |
| [process/workflow.md](process/workflow.md) | Git and PR workflow |
| [process/autonomy.md](process/autonomy.md) | What Claude may do alone, propose, or never do |
| [process/coding-conventions.md](process/coding-conventions.md) | Rust coding conventions |
| [decisions/](decisions/README.md) | Numbered architecture decision records |
| [open-questions.md](open-questions.md) | Topics still to discuss and settle |

Rule: a decision taken in conversation is recorded here **before** it is forgotten.
