# Editor

## Principles

- The editor is a **separate binary**, never shipped to players: each game builds its own from the
  `fresnel_editor` library ([ADR 0065](decisions/0065-editor-architecture.md)).
- Its interface (panels, inspectors, menus) uses **egui** ([ADR 0006](decisions/0006-egui-editor-in-house-game-ui.md)),
  drawn by the engine's renderer.
- The scene view uses **the real engine**: what you see is exactly the game.
- **Play** button: test instantly from the editor ([issue #144](https://github.com/PolyFacto/Fresnel/issues/144)).
- Luau scripts and assets hot reload inside the editor.

## Running it

A game's editor binary makes the app as the game does, then hands it to the editor:

```rust
let mut app = App::new(AppSettings::new(seed));
let world = app.world_mut();
world.insert_resource(content);   // the game's VirtualFileSystem
world.insert_resource(project);   // its ProjectSettings
world.insert_resource(registry);  // its SceneRegistry: the engine's components and the game's
let mut settings = EditorSettings::new("My game editor", "target/editor/layout.ron");
settings.scene = Some(VirtualPath::new("scenes/level.scene.ron")?);
fresnel_editor::run(&mut app, &jobs, settings)?;
```

The engine's own editor opens the test kit's hole: build, render and pack the kit first
(`crates/fresnel_platform/examples/minigolf_kit/main.rs`), then
`cargo run -p fresnel_editor --example minigolf_hole --release`.

## The shell

- **Scene view**, the central panel: the scene through the **editor camera**, the project's angle; middle button
  drag pans, the wheel zooms toward the cursor, **F** (cursor over the view) frames the selection, or the whole scene
  when nothing is selected (View › Frame scene, Frame selection). The editor camera is not the game's: saving a scene
  never saves where the editor looked.
- **Menu bar**: File › Open scene (the content's `.scene.ron` files), Save scene (back to the file the scene came
  from, in the engine's form, [scenes.md](architecture/scenes.md#saving)), Quit; View › Frame scene, and the debug
  view shown ([rendering.md](architecture/rendering.md#debug-view)).
- **Entities** (left: see [Selection](#selection)), **Inspector** (right), **Assets** (bottom: the content's tree, a double click on a scene opens
  it; an explorer that moves and renames files, their references following, comes with
  [issue #148](https://github.com/PolyFacto/Fresnel/issues/148)), **status bar** (the scene open, the frame time). Panels are resized by their edges; their sizes are kept
  between sessions in the settings' layout file.
- **Edit mode runs no game**: no game system ticks, no rules script runs; the scene shows what its file says, and
  saving the file elsewhere (by hand, from another tool) reloads it in the view. Scripts take effect with Play.

## Selection

What the founder edits is selected in the scene view or in the entity list; both show the same selection
([ADR 0066](decisions/0066-editor-selection-and-picking.md)).

- **Click** in the scene view: selects what the cursor shows, through the sprites' transparency (a click between a
  lantern's bars reaches the felt behind), the nearest sprite at that pixel. **Ctrl** toggles an entity in or out
  of the selection, **Shift** adds it. **Dragging** with the left button draws a box that selects everything showing
  within it (with the same keys). **Escape**, or a click on nothing, selects nothing.
- **Icons** stand for the entities that draw nothing: a bulb for a point light, a sun for a directional light, the
  sky over the ground for the ambient light, a dashed square for a trigger zone, a page for an entity holding only a
  script, a cross for a point (where the ball is put). They are drawn over the scene and picked first; the icons of
  entities standing nowhere (the ambient light) line up along the view's top edge.
- **Highlight**: an orange outline around the selected sprites (around what shows of them: an entity hidden behind
  another has none), an orange ring around selected icons, the selected rows of the list.
- **Entity list**: every entity of the scene by its number in the file, what it is (the name of its sprite, its
  light, its trigger zone, its script, or its first other component) and its tags; the filter keeps the entities
  whose number, name, tags or components contain its text. A click selects (Ctrl, Shift as in the view), a double
  click frames the entity in the view; the list scrolls to what is selected in the view.
- The selection is kept by the entities' numbers in the scene file: it survives the file's reloads and saves, and is
  cleared when another scene opens. A pick in the view answers a few frames later, which the eye does not notice.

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

- **Per-layer G-buffer views**, chosen from the View menu: albedo, normals, depth, roughness, metallic, emission,
  light alone, shadows, lights per tile, bloom, motion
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
