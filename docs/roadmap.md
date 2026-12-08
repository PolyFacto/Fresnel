# Roadmap

Each milestone is a **GitHub milestone**; its tasks are **GitHub issues**, each sized for one conversation and one PR.
Only the next two milestones are broken down into issues; later ones are broken down when they come closer.

Progress is tracked on the [GitHub Project board](https://github.com/users/PolyFacto/projects/5) (Todo → In Progress → In Review → Done).

## Milestones

| # | Milestone | Content | Visible result |
|---|---|---|---|
| M0 | **Foundations** | Cargo workspace, toolchain pinning, line endings, CI (Windows + Linux), lint configuration, `fresnel_core` basics (logging, profiling zones) | Green checks on every PR |
| M1 | **Core runtime** | Job system, archetype ECS with benchmarks, fixed-timestep loop, headless simulation | Performance figures: thousands of entities |
| M2 | **First pixels** | Window (`winit`), wgpu init, batched sprite rendering, input actions (keyboard, mouse, gamepad), profiling overlay v1 | A window with thousands of moving sprites |
| M3 | **Assets** | Layered virtual file system, loading, hot reload, RON scenes, Blender render script v1, atlas packer | The founder's Blender models in the engine |
| M4 | **Lighting v1** | G-buffer, deferred PBR, tiled light culling, HDR, bloom, tonemapping, quality presets | The first "stylish" render |
| M5 | **First playable prototype** | Luau integration, collisions v1, audio v1 | A character fighting in a lit scene |
| M6 | **Editor v1** | egui shell, scene view, placement, gizmos, Play mode, project settings (camera angle) | The founder builds scenes |
| Later | — | Shadows, GPU particles, volumes + post-processing, game UI + text + localization, reflections, radiance cascades, Steam integration, networking, modding | Order set by the first game |

## Rule

From M5 on, **the first game drives priorities**: it must be chosen before M5 starts.
