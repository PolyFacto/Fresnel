# Editor

## Principles

- The editor is a **separate binary**, never shipped to players: each game builds its own from the
  `fresnel_editor` library ([ADR 0065](decisions/0065-editor-architecture.md)).
- Its interface (panels, inspectors, menus) uses **egui** ([ADR 0006](decisions/0006-egui-editor-in-house-game-ui.md)),
  drawn by the engine's renderer.
- The scene view uses **the real engine**: what you see is exactly the game.
- **Play**: the scene as edited plays in the scene view, as the game runs it ([Play mode](#play-mode)).
- Luau scripts and assets hot reload inside the editor.

## Running it

A game makes its app in one function, which its game binary and its editor binary both call: the game binary spawns
its first scene in it and runs it, the editor plays the scene it edits in it. The editor binary makes the edited app
with the game's content and scene components, but none of its systems, then hands it to the editor:

```rust
let mut app = App::new(AppSettings::new(seed));
let world = app.world_mut();
world.insert_resource(content);   // the game's VirtualFileSystem
world.insert_resource(project);   // its ProjectSettings
world.insert_resource(registry);  // its SceneRegistry: the engine's components and the game's
let mut settings = EditorSettings::new("My game editor", "target/editor/layout.ron");
settings.scene = Some(VirtualPath::new("scenes/level.scene.ron")?);
settings.hints.field("Health", "points").range(0.0, 100.0).slider();   // optional: see Inspector
settings.game = Some(Box::new(game::make));   // Play: the game's app, without its first scene
settings.grid = GridSettings { step_m: 1.0, height_step_m: 0.1 };   // the kit's tile, its smallest rise
fresnel_editor::run(&mut app, &jobs, settings)?;
```

The engine's own editor opens the test kit's crypt hole (M8's demo): build, render and pack the kit and the test
scene's props first (`crates/fresnel_platform/examples/minigolf_hole/main.rs`), then
`cargo run -p fresnel_editor --example minigolf_hole --release`.

## The shell

- **Scene view**, the central panel: the scene through the **editor camera**, the project's angle; middle button
  drag pans, the wheel zooms toward the cursor, **F** (cursor over the view) frames the selection, or the whole scene
  when nothing is selected (View › Frame scene, Frame selection). The editor camera is not the game's: saving a scene
  never saves where the editor looked.
- **Menu bar**: File › New scene… (see [New files](#new-files)), Open scene (the content's `.scene.ron` files), Save
  scene, or Save prefab (Ctrl+S, see [Saving](#saving)), Project settings… (see [Project settings](#project-settings)),
  Quit; Edit › Undo (Ctrl+Z), Redo (Ctrl+Y or Ctrl+Shift+Z), New entity, New light ›, New volume ›, Copy, Duplicate,
  Delete, Make prefab…
  ([Placement](#placement)); View › Frame scene, the overlays, the light a prefab is shown under
  ([Editing a prefab](#editing-a-prefab)), and the debug view shown
  ([rendering.md](architecture/rendering.md#debug-view)); then the play bar ([Play mode](#play-mode)).
- **Tool bar**, under the menus while editing: the grid and what is being placed ([Placement](#placement)).
- **Entities** (left: see [Selection](#selection)), **Inspector** (right), **Content** (bottom: see
  [Content browser](#content-browser)), **status bar** (the scene open, marked `•` while it has unsaved changes, a warning
  while too many lights casting shadows meet somewhere in the scene view, which View › Show › Shadows stripes in red
  ([rendering.md](architecture/rendering.md#shadows)), and the frame time). A [prefab](#editing-a-prefab) opens in the editor as a scene does. Panels are resized by their edges; their sizes are kept between sessions in the settings' layout
  file.
- **Edit mode runs no game**: no game system ticks, no rules script runs; the scene shows what its file says, and
  saving the file elsewhere (by hand, from another tool) reloads it in the view. Scripts take effect with
  [Play](#play-mode).

## Selection

What the founder edits is selected in the scene view or in the entity list; both show the same selection
([ADR 0066](decisions/0066-editor-selection-and-picking.md)).

- **Click** in the scene view: selects what the cursor shows, through the sprites' transparency (a click between a
  lantern's bars reaches the felt behind), the nearest sprite at that pixel. **Ctrl** toggles an entity in or out
  of the selection, **Shift** adds it. **Dragging** with the left button draws a box that selects everything showing
  within it (with the same keys). **Escape**, or a click on nothing, selects nothing.
- **Icons** stand for the entities that draw nothing: a bulb for a point light, a lamp's shade over its beam for a
  spot light, a glowing panel for an area light, a sun for a directional light, the sky over the ground for the
  ambient light, a dashed square for a trigger zone, banks of mist for a volume, a splash for a decal, a page for an
  entity holding only a script, a cross for a point (where the ball is put). They are drawn over the scene and picked
  first; the icons of entities standing nowhere (the ambient light, a global volume) line up along the view's top
  edge.
- **Highlight**: an orange outline around the selected sprites (the whole sprite, through what stands in front of
  it), an orange ring around selected icons, the selected rows of the list.
- **Entity list**: every entity of the scene by its number in the file, what it is (the name of its sprite, its
  light, its trigger zone, its script, or its first other component) and its tags; the filter keeps the entities
  whose number, name, tags or components contain its text. A click selects, **Ctrl** toggles; **Shift** selects
  every row from the one clicked last (without Shift, here or in the view) to the one clicked, in the order shown,
  filtered or not, and **Ctrl+Shift** adds them ([issue #174](https://github.com/PolyFacto/Fresnel/issues/174)); a click
  below the rows selects nothing. A double click frames the entity in the view; the list scrolls to what is selected
  in the view.
- **A right click in the entity list** ([issue #170](https://github.com/PolyFacto/Fresnel/issues/170)): on an
  entity (selected first unless the selection holds it, which then stays as it is), New entity, New light ›, New
  volume ›, Copy, Paste, Duplicate, Delete, Make prefab…; on the empty part of the list, New entity, New light ›, New
  volume › and Paste. They are the Edit menu's
  entries, defined once: same command, same history step (Ctrl+Z undoes it), same shortcut shown. Those that cannot
  apply are greyed out, all of them while playing. **Paste** needs entities in the system's clipboard: the editor
  reads it at each right click, not every frame, which is why the Edit menu has no Paste (Ctrl+V pastes).
- The selection is kept by the entities' numbers in the scene file: it survives the file's reloads and saves, and is
  cleared when another scene opens. A pick in the view answers a few frames later, which the eye does not notice.

## Inspector

The right panel edits the selected entities' components without touching the scene file by hand
([ADR 0067](decisions/0067-editing-through-saved-forms.md)).

- Each component the selected entities all hold has its section, its fields in the order the file writes them,
  **every field shown**, those at their default value included (a white light's color). Changes show in the scene
  view at once.
- The widget comes from the field's value, through the component's saved form
  ([scenes.md](architecture/scenes.md#editing-components-by-name)), so that a game's own components show with no
  editor code: a number is dragged (or typed after a click), `true`/`false` is a box, `(red, green, blue)` a color
  button opening a picker plus its three channels (linear, as files write them), two to four numbers a vector
  (x, y, z, w), a list shows its elements with − and +, an option a box and its value, nested structs their own
  section, an enum's variant its name. The **unit** comes from the field's name, as files spell it: `_m` meters,
  `_deg` degrees, `_k` kelvins, `_lm` lumens, `_lux` lux, `_nits`, `_s` seconds; the label drops it
  (`intensity_lm`: "intensity", "800 lm").
- **Pack settings…**, under a sprite's `AnimatedSprite`, edits how its model is rendered and packed
  ([Pack settings](#pack-settings)).
- **Hints** refine a field where its value is not enough, given by the game's editor binary
  (`EditorSettings::hints`): `range(min, max)`, `slider()`, `asset(".png")` (a "…" button picks a file of the content
  whose name ends so), `unit("m")`, `drag_speed(5.0)`, `starts_at(value)` (the value an option takes when its box is
  ticked, instead of a blank one), `choices(values)` (an enum's variants to pick from in a list). The engine's
  components come with theirs: assets for sprites, scripts and collisions, non-negative intensities and sizes, `Turn`
  as a 0–3 slider, a spot light's cone (0–180°) and blend (0–1) as sliders, aims' elevations from −90° (straight
  down) to 90°, a decal's opacity and layers' weights (0–1) as sliders, a volume's shape picked in a list and its
  look's, fog's and ambient light's fields starting from the engine's defaults ([Volumes and decals](#volumes-and-decals)). An entity
  holding a `Decal` is named after its image in the entity list (`scorch`); one holding a `Volume` after its shape
  ("Box volume", "Global volume").
- Texts change once typed (Enter, or leaving the field): a path typed letter by letter would load each unfinished one.
- **Add component** lists the registered components the selected entities do not all hold; the new one starts blank
  (zeros, empty texts and lists, each field's default: a sprite's tint white, its region the whole texture), given
  to those lacking it. **Remove component** takes it from all.
- **Several entities selected**: the components they all hold; a field whose values differ shows `≠`; a change sets
  that field, and only it, on each (dragging `z` of nine pieces raises them all to the same height, each keeping its
  `x` and `y`).

## Undo and redo

Every edit the editor makes is recorded in the open scene's **history**
([ADR 0067](decisions/0067-editing-through-saved-forms.md)): the components it changed, their saved forms before
and after, by entity number. Ctrl+Z gives them back their values from before, Ctrl+Y (or Ctrl+Shift+Z) from after.

- A gesture is one step: a value dragged from press to release, a value typed until the field is left, the color
  picker until the pointer is released.
- While a text field is being typed in, Ctrl+Z undoes its typing, not the scene's edits.
- Placing, pasting, duplicating and deleting entities are steps too: undoing a placement removes what it placed,
  undoing a deletion brings the entities back under their numbers. A [gizmo](#gizmos) drag is one step, whatever
  the entities it changed.
- Opening another scene starts a new history.

## Saving

Ctrl+S (File › Save scene) writes the scene back to the file it came from, in the engine's form
([scenes.md](architecture/scenes.md#saving)): a file already in that form changes only on the lines of what was
edited, which is what its git diff shows. A file written by hand is rewritten in that form the first time (its
comments lost, [ADR 0040](decisions/0040-scene-files.md)).

- **Unsaved changes** are marked `•` after the scene's name, in the window's title and the status bar; undoing back
  to the saved state clears the mark.
- Closing the window, File › Quit, or opening another scene with unsaved changes asks first: **Save**, **Don't
  save**, or **Cancel** (Escape, a click beside the question).
- Saving reloads the file in the view a moment later (hot reload): the edits made in between are made again, as are
  unsaved edits when another tool changes the file; all but after undoing past the last save and editing again,
  which the log says.

## Play mode

The scene as edited, unsaved changes included, plays in the scene view as the game runs it: its simulation, its
scripts, its camera, its input, its sounds ([ADR 0068](decisions/0068-play-mode-in-an-app-of-its-own.md)).

- **Play** (Ctrl+P, the play bar after the menus) makes the game as its binary does (`EditorSettings::game`) and
  spawns the edited scene in it (a prefab open does not play: it is not a level); the edited scene is set aside, untouched. **Stop** (Ctrl+P again) drops the game:
  the scene is back exactly as it was, its selection and its history with it. A piece moved before playing again
  changes the next game.
- **Pause** (Ctrl+Shift+P) stands the game's time still and mutes its sounds; **Step** (Ctrl+Alt+P) runs one tick,
  paused; the **speed** slows the game down to ×1/2, ×1/4 or ×1/8. Pausing before Play starts the game paused, on
  its first tick.
- **Volume**: the game's sounds, under the game's own balance; low at first.
- **Maximize**: the scene view takes the panels' room while playing (the menu bar and the status bar stay).
- The scene view shows the game through its own camera, framed in the accent color; the status bar says Playing or
  Paused. The game hears the mouse over the scene view (where no menu covers it), follows the cursor wherever it
  goes, and hears the keys unless a text field is typed in. The editor camera waits for Stop.
- **While playing**, the entity list shows the played scene's entities and the inspector their values live,
  read-only (a torch's light as its script sets it); opening, saving and editing wait for Stop, and quitting stops
  the game first. The debug views work as while editing.
- **Hot reload** while playing, as in the game: scripts, sprites, sounds, tuning. The played scene itself does not
  reload when its file changes (it was read from the editor's text): the edited scene catches up at Stop
  ([issue #154](https://github.com/PolyFacto/Fresnel/issues/154)).
- Not yet: the entities the game spawns in code (the hole's ball, its aim) are not in the entity list
  ([issue #153](https://github.com/PolyFacto/Fresnel/issues/153)).

## Content browser

The bottom panel is the game's content, every layer merged, organized as the developer wants: no folder is imposed
([issue #148](https://github.com/PolyFacto/Fresnel/issues/148), [ADR 0074](decisions/0074-content-browser.md)).
Its layout follows Unreal's content browser.

- **The tree of folders** on the left: a click opens one, a right click lists what can be done with that folder
  alone (a folder tile's menu, below; only the Add entries on the root), whatever tiles are selected. A packed sprite (a folder holding `sprite.ron` and its
  pages) is one item, never a folder: the tools write it.
- **The bar**: **←** and **→** (back and forward through the folders opened, greyed out when there is nowhere to
  go), **+ Add** (New folder…, New scene…, New prefab…, Make prefab… of the selected entities, each in the folder open),
  the open folder's path (a click on a folder opens it), the **search**, the **filters** by kind (Prefabs, Sprites,
  Scenes, Scripts, Other), the **size** of the tiles (kept between sessions). A search or a filter shows the items of
  the open folder's whole tree.
- **The tiles**: folders first, then the items, each with its thumbnail (a sprite's first frame facing the camera,
  a prefab's first sprite's) or a glyph, a strip of its kind's color under it (prefabs blue, sprites green, scenes
  orange, scripts purple, other files grey), its name; the open scene's name brighter. Hovering one shows its path.
- **A click** selects an item, **Ctrl** toggles one; **Shift** selects every tile from the one clicked last
  (without Shift) to the one clicked, either way, in the order shown, a search or a filter included; **Ctrl+Shift**
  adds them, as in a file manager; a click beside the tiles selects nothing. **A double click** opens it: a folder
  in the browser, a scene or a prefab in the editor (asking first about unsaved changes), a script or another file in
  the system's application for it. A sprite does nothing.
- **A right click** on an item: Open (in the editor for a scene or a prefab), Show in the file manager, Rename… (**F2**), Duplicate…, Delete… (**Delete**),
  acting on the selection if it holds the item; on a folder, then, + Add's entries, adding into that folder. A right
  click beside the tiles gives + Add's entries, adding into the open folder. The keys answer while the pointer is
  over the browser (elsewhere, Delete deletes entities).
- **Dragging** items onto a folder (a tile, a folder of the tree, a folder of the path) moves them into it. Dragging a
  prefab or a sprite into the scene view places it ([Placement](#placement)); a decal's image is laid as a decal
  ([Volumes and decals](#volumes-and-decals)).
- **Back and forward** ([issue #174](https://github.com/PolyFacto/Fresnel/issues/174)): every folder opened (a tile, the tree,
  the path, a menu) is kept; the mouse's side buttons with the pointer over the browser, **Alt+←** and **Alt+→**, or
  the bar's arrows go back and forward through them, as in a web browser: opening a folder after going back drops what lay forward. A folder
  deleted since is skipped; moves made from the browser carry the folders visited along.
- **What a change did** shows above the tiles until closed, and in the log.

Every change goes through the file system, as another tool's would: hot reload sees it.

- **In every layer**: an entry is moved, renamed, duplicated or deleted in every layer of the content holding it
  (the test kit's hole reads four: the packed sprites in `target/`, the sounds, the kit's content, the hole's), never
  carried from one to another. A new folder goes into the top layer holding the folder it is made in.
- **References follow moves.** Moving or renaming a file or a folder rewrites the paths that name it, or a file
  inside it, in every scene and prefab of the content, as text: only those strings change, the rest of the file
  stays byte for byte (comments, layout), and the git diff shows those lines only.
- **The open scene** is updated in place, unsaved changes included: it keeps being edited where it went (the title
  says so), its entities and its history name the new paths, its selection stays.
- **Scripts are pointed at, not rewritten**: the lines of Luau scripts and other RON files naming a moved path are
  listed (`scripts/rules.luau:12: …`), to change by hand. Code naming a path (the hole's demo opens
  `scenes/course.scene.ron`) is not seen either.
- **Packed sprites**: a moved sprite says where its next `fresnel_tools pack` must write (`--output <its directory
  now>`), or packing writes it at its old place again. Its pack settings, next to its model, need nothing
  ([ADR 0072](decisions/0072-per-asset-pack-settings.md)).
- **Deleting** asks first, listing what is deleted and what still names it; it is for good (git brings back what was
  committed). The open scene or prefab, or a folder holding it, is not deleted: open another one first.
- No undo for changes to files; nothing changes while playing.

## Placement

Levels are built from **prefabs**: files in the scene's form, `prefabs/<name>.prefab.ron`, whose entities stand
around the point they are placed at ([ADR 0069](decisions/0069-prefabs-copied-and-numbers-never-reused.md)). A
lantern is two entities (its post, its torch's light above it), the cup three (the piece, its trigger zone, the
flag's light). A placed prefab is a **copy**: the scene holds its entities, which can be changed one by one, and
changing the prefab's file later ([Editing a prefab](#editing-a-prefab)) does not change them. The test kit's prefabs are in
`crates/fresnel_platform/examples/minigolf_hole/content/prefabs`.

In isometric, one screen point maps to a whole line in depth: what is placed lands **on a horizontal plane**, and the
gizmos' vertical arrow moves it up and down ([Gizmos](#gizmos)).

- **Placing**: a prefab or a sprite dragged out of the [content browser](#content-browser) into the scene view
  follows the cursor on the plane, **R** turns it a quarter turn (as the [rotation gizmo](#gizmos) turns entities),
  and it is placed where it is dropped; dropped outside the view, or **Escape**, places nothing. What was placed is
  selected; new entities take numbers no entity of the scene ever had.
- **Grid** ([issue #177](https://github.com/PolyFacto/Fresnel/issues/177),
  [ADR 0077](decisions/0077-editor-grid-drawn-by-the-renderer.md)): shown by default while editing, out to the view's
  edges, on the plane's height: a faint line between the cells, a brighter one every 10 cells, the lines too dense
  for the zoom fading away; the world's axes through the origin, X red and Y green. It lies under the sprites,
  faintly visible through what stands in front of it. The tool bar (or View › Grid) hides it, except while placing,
  when the cell under what is placed is outlined. **Snap**
  (**G**, or the tool bar) puts what is placed at the center of a cell; the **cell** and the **height step** are set
  in the tool bar, and come from the game's editor binary (`EditorSettings::grid`: the mini golf's 1 m tiles, 10 cm
  steps). The **plane height** is set in the tool bar too. The grid is an editing aid, not a game constraint.
- **Copy** (Ctrl+C), **paste** (Ctrl+V): the selected entities go to the system's clipboard as a prefab's text;
  pasting places them as a prefab, in this scene or another one (or another editor): they follow the cursor, a
  click places them and placing goes on, **Escape** or a right click stops. **Duplicate** (Ctrl+D) places a
  copy of the selection, from its height. **Delete** (Delete) removes the selected entities.
- **New entity** (Ctrl+Shift+N): an entity holding only a `Position`, at the center of the view on the plane (snapped
  to a cell's center when the grid snaps), selected for the inspector's **Add component** to fill it (a trigger zone,
  a light, a script). It has a new number and an icon where it stands; one that should stand nowhere (a script
  alone) has its position removed in the inspector, and its icon goes to the row along the view's top edge.
- **New light ›** ([issue #185](https://github.com/PolyFacto/Fresnel/issues/185)): a point, spot or area light,
  already lit, 2 m over the center of the view on the plane, selected: a point light of 800 lm reaching 3 m; a spot
  of 800 lm reaching 8 m in Blender's cone (45°, blend 0.15); an area light of 2,000 lm, 1 × 0.5 m, reaching 6 m;
  spot and area lights shining straight down. A light added blank through **Add component** would give no light
  and reach nowhere.
- **New volume ›** ([issue #189](https://github.com/PolyFacto/Fresnel/issues/189)): a box, a cylinder, a sphere or a
  global volume ([Volumes and decals](#volumes-and-decals)).
- Placed pieces move, turn and resize with the [gizmos](#gizmos). A drag starting on a sprite draws a selection
  box: it does not move the sprite.

## Editing a prefab

A prefab is built and tuned as a scene is ([issue #171](https://github.com/PolyFacto/Fresnel/issues/171),
[ADR 0075](decisions/0075-prefabs-edited-as-documents.md)): a double click on it in the content browser (or Open in its
right-click menu) opens it in the editor, asking first about the open document's unsaved changes.

- **Everything that edits a scene edits it**: selection, inspector, undo, gizmos, placement (a prefab dragged into
  another one is copied into it), copy and paste, New entity. Ctrl+S (File › Save prefab) writes it back; the window's
  title and the status bar name it.
- **Its origin**, the point it is placed at, is the world's (0, 0, 0): its entities' positions are relative to it,
  a torch's light 0.575 m above the post standing on it. Framing the whole prefab (F) shows the origin too: an empty
  prefab opens on it, where the [grid](#placement)'s red and green axes cross.
- **Its light**: a prefab holds no ambient light (the hole's night is an entity of the hole), so the editor lights it,
  as View › Prefab lighting chooses: **Neutral**, the sprites as drawn at the game's exposure, to see what is built;
  **In the dark**, only the prefab's own lights and glows, as a dark scene shows them, to tune a torch or the ball's
  glow. That light is the editor's: never saved, never in the entity list. A prefab holding its own ambient light is
  shown under it.
- **It does not play**: Play is greyed out while a prefab is open (a prefab is not a level).
- **Saving changes what is placed from then on**: the copies already in the holes stay as they were
  ([Placement](#placement)). Its content browser thumbnail follows.
- Its entities keep their numbers as edited, gaps included: placing gives them new ones anyway.

## New files

File › New scene…, the content browser's + Add › New prefab… and Edit › Make prefab… ask for a name, then write
`<name>.scene.ron` (an empty scene, then opened), `<name>.prefab.ron` empty (then opened, to be set up from nothing,
[Editing a prefab](#editing-a-prefab)), or `<name>.prefab.ron` of the selected entities (around the first one's
position) into the folder the [content browser](#content-browser) shows, never replacing a file. Prefabs are
found wherever they lie. The hole's demo plays another scene with `--scene=`:
`cargo run -p fresnel_platform --example minigolf_hole --release --features dev -- --scene=scenes/<name>.scene.ron`.

## Volumes and decals

A place's own mood ([volumes.md](architecture/volumes.md), [ADR 0080](decisions/0080-volumes-and-post-processing.md)) and the marks
laid on its surfaces ([ADR 0081](decisions/0081-deferred-decals.md)) are drawn in the editor
([issue #189](https://github.com/PolyFacto/Fresnel/issues/189)).

- **New volume ›** (Edit menu, the entity list's right click): a box (4 × 4 × 3 m), a cylinder (2 m across, 3 m
  high) or a sphere (2 m across), standing on the grid's plane at the center of the view, with a 1 m blend margin;
  or a global volume, standing nowhere (its icon goes to the row along the view's top edge), the scene's own look.
  The new entity holds its position and its `Volume` alone, selected: what the place changes is added in the
  inspector (**Add component**: `PostProcess`, `Fog`, `AmbientLight`).
- **The inspector**: the volume's shape is picked in a list (Box, Cylinder, Sphere, Everywhere), each starting at
  the new one's size; its margin and sizes are never negative; a higher `priority` wins where volumes overlap. Each
  field of its look and its fog has a box: ticked, the volume sets it, starting from the engine's default (white
  balance 6,500 K, saturation 1, no fog…), which changes nothing until it is moved; unticked, the field falls to
  the volumes around. The white balance is in kelvins, from a candle's 1,800 K to a blue sky's 100,000 K, and its
  tint from −150 to 150, as Blender's node takes them; the color balance's lift, gamma and gain are each Blender's
  base value and its color; the saturation, the bloom, the vignette and the film grain are sliders, and so are the
  reflections' intensity (0 to 1) and max roughness (0 to 1, starting at 0.6:
  [rendering.md](architecture/rendering.md#reflections-by-place)). The fog's
  density varies by a slider from 0 to 1, its height's variation is never negative and its swirls are no smaller
  than 25 cm, smaller ones shimmering in the volumetric fog ([#220](https://github.com/PolyFacto/Fresnel/issues/220)).
  A volume's ambient light ([#194](https://github.com/PolyFacto/Fresnel/issues/194)) has the same boxes for its
  sky's color, its ground's and its illuminance, starting from the engine's white light; the scene's own ambient
  light is the one of an entity without a volume, and what it leaves unticked is the engine's.
- **Live preview**: while editing, the volumes are weighed at the center of the view: panning into a crypt shows its
  mood as the player would see it there, fading across its margin. While playing, the game's camera decides, as in
  the game.
- **Decals** are laid by dragging a decal's image (packed with `decal: true`, [asset-pipeline.md](asset-pipeline.md#decals))
  from the content browser into the scene view: it lies where it is dropped, on the grid's plane, aimed straight down, at its image's
  size. Its gizmos scale it and set its depth, the turning ring turns it, and the aiming dome tilts it onto a wall
  ([Gizmos](#gizmos)); its opacity, layers, emission and fades are in the inspector. A decal is selected through its
  icon: it draws nothing of its own to click.
- **Overlays**: View › Volumes draws every volume and its margin ([Visual debugging](#visual-debugging)).

## Gizmos

Handles drawn over the scene view change the selected entities by hand. They keep their size on the screen whatever
the zoom, are drawn thicker than the debug lines, and brighten under the cursor; a drag starting on one moves the
handle instead of drawing a selection box. A drag changes **every selected entity** it applies to, shows what it
changes beside the cursor, and is one step of the [history](#undo-and-redo). Gizmos hide while placing and playing.

The gizmos stand on the selected entity nearest the selection's middle (the first in number among equals): a
selection of pieces standing on cells turns around one of them, and stays on cells.

- **Moving**: an arrow along each axis of the world, drawn as the projection shows it, in Blender's colors (X red,
  Y green, Z blue), and a square on the ground between the X and Y arrows. An arrow moves the selection along its
  axis; the square, across the ground under the cursor. While the grid snaps, by whole cells along the ground and
  height steps upwards: every entity moves by as much, so pieces standing on cells' centers stay there and a
  lantern keeps its torch over its post. An axis pointing at the camera has no arrow.
- **Turning**: a ring on the ground, shown when a selected entity can face another way (a piece with a `Turn`, a
  sprite with a heading). Dragging it around turns the selection by the angle swept: positions turn around the
  gizmos, pieces turn their `Turn`, trigger zones swap their sides, sprites without a `Turn` face the new way
  (`heading_deg`), spot and area lights and decals shine or lie the new way (`aim_heading_deg`), volumes' boxes turn
  (`heading_deg` of their shape): a lamp placed turned keeps its light on the right side. Shown for spot and area
  lights, decals and boxed volumes too, as a box volume's own heading ring. By quarter turns when a piece with a `Turn` is selected, as pieces only turn so; else freely, by
  15° steps while the grid snaps.
- **Point lights**: the sphere the range reaches, drawn as isometric shows it: its equator (the circle around the
  light at its height) with a knob, its outline faint, and the pool where it meets the ground (the grid's plane
  height), veiled. Dragging the equator sizes the range; the other selected lights' ranges grow by as much. By
  height steps while snapping.
- **Spot lights**: the cone cut at its range, as the overlay draws it (below), a knob on its edge and one at its
  tip. Dragging the edge opens or closes the cone (`cone_angle_deg`, by 15° steps while snapping); the tip sizes
  the range along the axis (by height steps). The other selected spots open by as much; the other selected lights'
  ranges, of every kind, grow by as much, as a point light's equator grows them.
- **Area lights**: the rectangle, as the overlay draws it, and a knob on the middle of each side. Dragging one
  moves that side and the opposite one as much the other way, so that the rectangle keeps its center, the entity's
  position (`width_m`, `height_m`); with **Shift** held, the dragged side alone moves and the position half as far,
  as a trigger zone's face. The other selected area lights grow by as much; by height steps while snapping.
- **Aiming** a spot or an area light, or a decal: the sun's dome (below) around the light, turned over: the knob is where the
  light shines, its line from the light its axis, and a line goes from the knob to its foot on the circle around
  the light. Dragging the knob moves the foot: its direction from the light is the aim's heading, and the nearer the
  light, the farther from the horizon (`aim_heading_deg`, `aim_elevation_deg`, by 15° steps while snapping). The
  light stays in the half it aimed at when grabbed, under the horizon or over it, a light along the horizon going
  down: dragging the knob over the edge of the dome would leap between the two, and almost every lamp of a hole
  shines down, or along the horizon for a window. To light upwards (a spot on the ground lighting a sign), type a
  positive elevation in the inspector once: the knob then turns it in the upper half. The other selected spot and
  area lights turn by as much.
- **The sun** (a directional light): a dome over the ground, around the entity, or around the view's center if it
  stands nowhere. The knob is the sun in the sky, its line to the dome's center the way its light goes, and a line
  drops to its foot on the ground. Dragging the knob moves the foot across the ground: its direction from the center
  is the sun's heading, and the nearer the center, the higher the sun (`heading_deg`, `elevation_deg`, by 15° steps
  while snapping).
- **Trigger zones**: the box, its faces towards the camera veiled and what lies behind it faint (a wire box alone
  reads both ways in isometric), its footprint on the ground (the grid's plane height), and a knob on each face.
  Dragging a knob moves its face and the opposite one as much the other way: the box keeps its center, the entity's
  position, which a torch's light shares with its zone. With **Shift** held, the dragged face alone moves and the
  opposite one stays: the entity's position moves half as far, and everything it holds with it (a torch's light).
  The other selected zones grow by as much along that axis; by height steps while snapping.
- **Volumes** ([Volumes and decals](#volumes-and-decals)): a box volume is drawn and sized as a trigger zone, in the
  volumes' cyan; a cylinder shows its top circle, its sides and its footprint, with a knob on its side for the
  radius and one on each end for the height (both ends moving, or the dragged one alone with **Shift**); a sphere
  its outline, its equator, its footprint and a knob for the radius. The **blend margin** is the shape grown by it,
  outlined fainter, with its own knob beyond the shape: dragging it sizes the margin, never below none. The other
  selected volumes grow by as much. A global volume has no handle.
- **Decals**: the box a decal paints within, drawn as a trigger zone's in the decals' violet. The knobs on its sides
  scale the image, keeping its proportions and its box's center (`scale`); those on its ends, along its aim, set how
  deep it reaches (`depth_m`).

Handles are drawn over the guides (veils, outlines, footprints). Where handles cross (a torch's zone and the arrows
on its light), the one drawn on top, the knob, is grabbed.

Entities have no scale: a sprite shows at the size it was rendered at ([ADR 0026](decisions/0026-sprite-renderer.md)).
Later, with the features they handle: point-by-point polygon editing, effects' boxes.

## Visual debugging

- **Per-layer G-buffer views**, chosen from the View menu: albedo, normals, depth, roughness, metallic, emission,
  light alone, shadows, lights per tile, bloom, motion
- **Overlays**, turned on and off from the View menu, off at first, drawn for the whole scene
  ([issue #143](https://github.com/PolyFacto/Fresnel/issues/143), [ADR 0070](decisions/0070-editor-overlays.md)):
  - **Collision**: every edge of every piece's collision mesh, where the piece stands and turned with it, in its
    surface's color, with a legend of the surfaces in the view's bottom right corner. A surface's color comes from
    its name, the same in every game and in the demos; two names may share one, which the legend shows.
  - **Trigger zones**: each zone's box, as its gizmo draws it.
  - **Volumes**: each volume's shape and its blend margin, as its gizmo draws them.
  - **Lights**: each point light's reach (the sphere's outline, its equator, its pool of light on the grid's
    plane); each spot light's cone cut at its range (its edge: the circle at its range and the cone's outline from
    the light, which a cone seen along its axis lacks), the circle where its blend starts and its axis, faint, and
    the pool where it meets the grid's plane, veiled; each area light's rectangle, veiled when its lit side faces
    the camera, with a short line the way its lit side faces. As their gizmos draw them.
  - **Grid**: the same as the tool bar's, while editing; drawn by the renderer, not with the overlays
    ([ADR 0077](decisions/0077-editor-grid-drawn-by-the-renderer.md)).

  The selection's are drawn brighter, the rest faint; while editing, the selection's zones and lights are left to
  their gizmos. The overlays show over the game while it plays, through its camera: the ball against what it
  collides with. They are drawn by the editor over the picture, as the gizmos are, never hidden by what stands in
  front of them, without touching the game's world.

## Project settings

Per-project settings include the **camera angle** (see [rendering.md](architecture/rendering.md#projections)).
They live in the game's `project.ron` ([asset-pipeline.md](asset-pipeline.md#project-settings)), which File ›
Project settings… edits ([issue #145](https://github.com/PolyFacto/Fresnel/issues/145),
[ADR 0071](decisions/0071-project-settings-panel.md)), when the game's editor binary gives its path
(`EditorSettings::project_file`):

- **Each setting has its widget**: the camera's elevation and yaw are sliders in degrees, the sprites' directions
  and pixels per meter number fields. Hovering a setting shows its meaning, the same sentence the file writes above
  it (`Setting::meaning`).
- **The checks are loading's**: any value can be typed, and a value the game would refuse at startup shows its reason
  under its widget (`` `camera_elevation_deg` is 95.0, expected between 0 and 90 ``); Save waits until every value
  is accepted.
- **Any change warns** that every sprite must be rendered again with `fresnel_tools render … --project <file>` and
  packed: the settings describe how the sprites were made. The warning is logged again once saved.
- **Save writes `project.ron` as it is written by hand**: the comment lines heading the file are kept, then each
  setting under its meaning. Comments beside the settings are not kept. Cancel, Escape or a click beside the panel
  drops the changes.
- **Nothing changes in the open editor**: the scene view keeps the angle it opened with. The game and the editor
  read the settings when they open (ADR 0036).

Later, the editor will let the founder try angles live on greybox primitives before committing to one
([roadmap](roadmap.md#why-greybox-primitives-wait)).

## Pack settings

How one sprite is rendered and packed, where the project's defaults do not suit it, lives in the
[pack settings](asset-pipeline.md#pack-settings) file next to its Blender model (`hero.pack.ron`), which the
inspector edits ([issue #73](https://github.com/PolyFacto/Fresnel/issues/73),
[ADR 0072](decisions/0072-per-asset-pack-settings.md)):

- **Pack settings…**, in the `AnimatedSprite` section of the inspector, opens the panel of the sprite the selected
  entities draw. It is disabled, saying why when hovered, when they draw several sprites, when the sprite is not
  loaded, when it does not name its model (packed before the tools recorded it: render and pack it again), or when
  the game's editor binary gives no project settings file (`EditorSettings::project_file`), whose directory the
  model's path starts from.
- **The panel** is the project settings' ([Project settings](#project-settings)), with these settings: the
  **directions**, the project's unless **Own** is ticked; the **mipmap levels**, 0 to 2; a box for each layer kept
  **uncompressed** (`albedo`, `orm`, `emission`); what casts its **shadows**, a choice of `object`, `collision` and
  `screen_space` ([ADR 0073](decisions/0073-shadow-casting-setting.md)); whether it **takes decals**, its model's
  default unless **Own** is ticked; whether it **is a decal**'s image, rendered from above
  ([ADR 0081](decisions/0081-deferred-decals.md)); its **tile**, the two sides in meters once **Laid edge to edge**
  is ticked ([ADR 0085](decisions/0085-tiles.md)). A model without the file opens on the defaults; saving writes it.
- **Any change says what it means**: pack the sprite again (`fresnel_tools pack <rendered directory> --output
  <its directory in the content> --project <file>`), and render it first when its directions or its shadows change; logged again
  once saved. Nothing changes in the open editor: the packed sprite reloads once packed again.

## Greybox primitives

The editor can **generate basic primitives** (cube, cylinder, sphere, ramp, plane), drawn directly into the G-buffer,
to prototype a level before final assets exist. Not in M7 ([roadmap](roadmap.md#why-greybox-primitives-wait)).

## Particle editor

The founder makes effects without code ([issue #103](https://github.com/PolyFacto/Fresnel/issues/103), M10 VFX v1):
- a panel editing an effect asset: emitters, spawn rate and bursts, lifetime, speed, gravity, size, color and
  emission over life (curves and gradients), texture or flipbook, light emitted;
- **live preview in the scene view**, in the real renderer: the effect replays as values change (play, pause,
  restart, slow motion), with its cost (particles alive, GPU time);
- effects placed in scenes with the gizmos; saved as a RON asset that games hot reload.

Decals are placed like any entity, with a gizmo for their box.

## Game UI editor

A visual editor for the **in-house game UI** (menus, HUD, inventory): placement, anchoring, styles, live preview.
Details to be defined.
