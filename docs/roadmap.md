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
| M4 | **Lighting v1** | G-buffer, deferred PBR, tiled light culling, HDR, bloom, tonemapping, anti-aliasing, quality presets | The first "stylish" render |
| M5 | **Shadows v1** | Screen-space shadows chosen by prototype ([ADR 0052](decisions/0052-screen-space-shadows.md)), each sprite's thickness exported by Blender; made stable, smooth and cheap enough for the Low tier, with the presets' options | Pillars and characters cast shadows under torches and the sun |
| M6 | **First playable prototype** | Luau integration and script API, collisions v1 (a rolling ball against the course's meshes, exported from Blender), aiming with mouse and stick, audio v1 | One mini golf hole played in the dark, lit by the ball |
| M7 | **Editor v1** | egui shell, scene view, selection, inspector and undo, placement of prefabs, asset explorer, gizmos, overlays, Play mode, project settings | The founder builds a mini golf hole and plays it, without touching a text file |
| M8 | **VFX v1** | How effects are made (ADR), GPU particles, deferred decals, particle editor | Fire, smoke, sparks and scorch marks in a lit scene, tuned in the editor |
| M9 | **Editor UI/UX design** | The editor's UI components (widgets, theme) and features brought in from Layzi, the founder's 3D modeling software made with egui; the layout stays the editor's own | The founder edits a hole with widgets as comfortable as Layzi's |
| Later | — | Volumes + post-processing, greybox primitives and live camera angles in the editor, game UI + text + localization, reflections, radiance cascades, Steam integration, networking, modding | Order set by the first game |

## Rule

From M6 on, **the first game drives priorities**: it must be chosen before M6 starts. It is a mini golf in the
dark ([ADR 0055](decisions/0055-first-game-mini-golf-in-the-dark.md)).

## Why greybox primitives wait

Trying camera angles live in the editor needs greybox primitives, real 3D drawn into the G-buffer: sprites are
rendered at one angle. The mini golf's angle is settled and its kit rendered at it, so M7 only edits the project
settings (with a warning that changing the angle means rendering the sprites again); the primitives come with the
game that needs to choose its angle.

## Why the editor's design has its own milestone

M7 gives the editor its features with egui's default look, enough to build a hole. The founder made Layzi, a 3D
modeling software, with egui: its components and features are tried already, and the editor takes them over in one
pass rather than designing widgets twice. The editor's layout (panels around the scene view) stays its own. The pass
waits until the editor's features (M7) and the particle editor (M8) exist, so that it covers every panel at once.

## Why effects have their own milestone

Effects (particles and decals) used to sit in "Later". The founder wants them in every game, with an editor to make
them without code, so they get a milestone, broken down into issues early so that the needs are recorded. It comes
after M7 because the particle editor lives in the editor. The particles and decals themselves need only M4: if the
first game needs them sooner, they can move ahead of M6 or M7, the particle editor staying after M7.

## Why shadows have their own milestone

Shadows used to sit in "Later", ordered by the first game. They come right after lighting because every game
needs them: a lit scene without them lets light pass through walls and pillars. They are a milestone of their own, not part of M4,
because pre-rendered sprites exist only as seen from the camera: the technique (screen-space, proxy shapes, or both)
must be chosen by prototypes first, and that research must not hold back M4's visible result
([rendering.md](architecture/rendering.md#pipeline-stages)). The prototype chose screen space alone, which adds no step to making
an asset ([ADR 0052](decisions/0052-screen-space-shadows.md)).
