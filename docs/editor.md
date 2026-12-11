# Editor

## Principles

- The editor is a **separate binary**, never shipped to players.
- Its interface (panels, inspectors, menus) uses **egui** ([ADR 0006](decisions/0006-egui-editor-in-house-game-ui.md)).
- The scene view uses **the real engine**: what you see is exactly the game.
- **Play** button: test instantly from the editor.
- Luau scripts and assets hot reload inside the editor.

## Isometric placement

In isometric, one screen point maps to a whole line in depth. Hence:
- placement **on the ground** (optional isometric grid, toggleable snapping);
- a separate **height handle**;
- the grid is an editing aid, not a game constraint.

## Gizmos

- Translation arrows along the 3 world axes, drawn in isometric projection
- Rotation around the vertical axis
- Resize handles on volume faces; point-by-point polygon editing
- Dedicated gizmos: light radius, spotlight cone, volume blend margin, trigger areas

## Visual debugging

- **Per-layer G-buffer views**: albedo, normals, depth, roughness, metallic, emission, lighting only
- Light, volume and collision overlays

## Project settings

Per-project settings include the **camera angle** (see [rendering.md](architecture/rendering.md#projections)).
They live in the game's `project.ron` ([asset-pipeline.md](asset-pipeline.md#project-settings)), which the editor
will edit ([issue #145](https://github.com/PolyFacto/Fresnel/issues/145), M7). Later, the editor will let the founder
try angles live on greybox primitives before committing to one ([roadmap](roadmap.md#why-greybox-primitives-wait)).

## Greybox primitives

The editor can **generate basic primitives** (cube, cylinder, sphere, ramp, plane), drawn directly into the G-buffer,
to prototype a level before final assets exist. Not in M7 ([roadmap](roadmap.md#why-greybox-primitives-wait)).

## Particle editor

The founder makes effects without code ([issue #103](https://github.com/PolyFacto/Fresnel/issues/103), M8 VFX v1):
- a panel editing an effect asset: emitters, spawn rate and bursts, lifetime, speed, gravity, size, color and
  emission over life (curves and gradients), texture or flipbook, light emitted;
- **live preview in the scene view**, in the real renderer: the effect replays as values change (play, pause,
  restart, slow motion), with its cost (particles alive, GPU time);
- effects placed in scenes with the gizmos; saved as a RON asset that games hot reload.

Decals are placed like any entity, with a gizmo for their box.

## Game UI editor

A visual editor for the **in-house game UI** (menus, HUD, inventory): placement, anchoring, styles, live preview.
Details to be defined.
