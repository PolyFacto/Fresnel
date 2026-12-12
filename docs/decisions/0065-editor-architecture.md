# 0065 — Editor architecture: a library each game runs, egui drawn by the engine's own painter

- **Status**: Accepted
- **Date**: 2026-12-12

## Context
M7 starts the editor ([issue #138](https://github.com/PolyFacto/Fresnel/issues/138)): a shell the next tasks fill
(selection, gizmos, inspector, Play). [ADR 0006](0006-egui-editor-in-house-game-ui.md) chose egui for its interface
and a separate binary, never shipped. Three facts shape how:
- A game's scene files hold the game's own components, registered in Rust; its scripts call its own libraries. An
  editor built once by the engine cannot read them.
- `egui-wgpu` 0.38, egui's official painter, needs wgpu 30; the engine is on wgpu 31.0.1. Waiting for it would tie the engine's wgpu upgrades to egui's.
- The windowed runner (`fresnel_platform`) owns the window, the event loop and the renderer; the editor needs all
  three without forking them.

## Decision
- **`fresnel_editor` is a library.** Each game builds its own editor binary next to its game binary: the app made
  as the game makes it (its components registered, its content mounted), then `fresnel_editor::run`. The engine's
  repository has its own, on the test kit's hole (`cargo run -p fresnel_editor --example minigolf_hole`). Only the
  game binary ships.
- **The runner takes a host.** `fresnel_platform::run_hosted` takes a `Host` (`open`, `window_event`, `render`);
  `run` is `run_hosted` with the game's host, which renders the world as before. The editor's host gives window
  events to egui first: an event egui uses (a click on a panel, a key typed in a field) goes no further; the
  runner's own management events (resize, close, focus) are always handled.
- **egui is drawn by the engine.** `fresnel_render` gains a UI painter with engine-native types and no egui
  dependency (`UiFrame`: textured triangles in points, clipped, and texture changes; `Renderer::render_ui`). The
  editor translates egui's output into it (`paint.rs`). Colors stay as egui gives them, sRGB-encoded and
  premultiplied, blended in that space as egui expects. The painter is created on the first `render_ui`, so a game
  never builds it.
- **The scene view is an image.** `render_ui` draws the scene offscreen, at the scene view's size in pixels and
  through its camera (`ScenePanel`), then the UI over a black surface, sampling that image as one of its textures.
  The editor camera is the editor's, not a world resource: the game's camera, saved in scenes and moved by scripts,
  is untouched.
- **Fixed panels.** egui's resizable side, top and bottom panels around a central one; no tab docking, which would
  need a new crate (`egui_dock`). Their sizes are kept between sessions in a RON file of egui's memory.
- **No system file dialog.** `rfd` is not allowed ([ADR 0003](0003-dependency-policy.md)); scenes are opened from a
  list of the content's `.scene.ron` files, or from the asset browser.
- **Always `dev`.** The editor depends on `fresnel_platform` and `fresnel_render` with `dev`: hot reload, debug
  views, the log of what reloads.
- **Edit mode runs no game.** While editing, no game system ticks and no rules script runs: the scene stays as its
  file describes it, reloaded when the file changes. Play ([issue #144](https://github.com/PolyFacto/Fresnel/issues/144))
  will run the game in the editor, and decide how the editor's host and the game's systems share the app.

## Consequences
- A game's editor knows the game's components and scripts with no plugin system: it is the game, with the editor's
  host instead of the game's.
- The engine's wgpu stays free of egui's pace. The painter is about 900 lines to maintain, tested without a GPU for
  its translation and with naga for its shader.
- Games pay nothing: no egui in their dependency tree, no UI pipeline built, the same frames.
- The scene is drawn into an image the size of the view, not of the window: the frame costs the same as the game's
  at that size, plus the UI pass.
- The scene in edit mode looks as the file says, not as the game shows it after its scripts run: in the dark hole,
  the torches the scripts light are out. The debug views (albedo, normals…) show the scene whatever its lighting.
- Panels cannot be torn off or tabbed; if editing needs it, a new ADR weighs `egui_dock`.

## Rejected alternatives
- **One editor binary built by the engine, loading games as plugins** (dynamic libraries): Rust has no stable ABI;
  a plugin system costs more than each game building its editor.
- **egui-wgpu**: holds the engine on wgpu 30, or forks egui-wgpu to port it.
- **The editor drawing the scene into a corner of the window** (a viewport, no image): the UI could not overlap
  the scene (menus, tooltips) without drawing it twice, and every pass would need a viewport.
- **The editor camera as the world's `Camera` resource**: saving a scene would save the editor's view, and Play
  would start where the editor looked.
- **Running the game's systems while editing**: scripts would move things the founder is placing; the editor
  edits what the file says, Play shows what the game does.
