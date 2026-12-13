# 0074 — Content browser: one Unreal-like browser, changes in every layer, references rewritten as text, assets following moves

- **Status**: Accepted
- **Date**: 2026-12-13

## Context

[Issue #148](https://github.com/PolyFacto/Fresnel/issues/148) turns the editor's asset browser (tabs of prefabs,
sprites, scenes, scripts, all files) into an explorer: folders, rename, move, duplicate, delete, references
following moves, acting on the content's layers, packed sprites moving as one item, every change seen by hot reload.
The founder asked for a browser inspired by Unreal's content browser, organized as the developer wants.

Constraints:

- The content is layered ([ADR 0033](0033-layered-virtual-file-system.md)): the test kit's hole reads four layers
  (packed sprites in `target/`, sounds, the kit's content, the hole's). A file may lie in several, the top one read.
- Scenes and prefabs name assets by path; the open scene names them through handles, and its components
  `Script` and `PresentationScript` by path.
- Scene files are written by hand too: comments and layout must survive a move.
- Packed sprites are written by `fresnel_tools pack`, whose output path is given on its command line.

## Decision

- **One browser, Unreal's layout**: the folder tree on the left; a bar with + Add (folder, scene, prefab), the open
  folder's path, a search, filters by kind and the tiles' size; tiles with thumbnails or glyphs and a strip of their
  kind's color. A search or a filter shows the open folder's whole tree. The old tabs go: kinds are filters. Glyphs
  need egui's monochrome emoji font (a feature of an allowed crate), turned on for the editor only.
- **No folder is imposed**: new scenes and prefabs go into the folder the browser shows; prefabs are found anywhere.
- **Placing is dragging**: a prefab or a sprite dragged out of the browser into the scene view is placed where it is
  dropped (R turns it, Escape cancels). Clicking a tile selects it, as in a file manager. Paste and duplicate keep
  placing a series by clicks.
- **Changes in every layer holding an entry**: moving, renaming, duplicating and deleting change the entry in each
  layer it lies in, never carry it from one layer to another (an override moves with what it overrides; nothing is
  left below to show again at the old path). A new entry goes into the top layer holding its folder. Names differing
  only by case are refused, as the file system refuses them ([ADR 0033](0033-layered-virtual-file-system.md)).
  These operations live in `fresnel_assets`' `VirtualFileSystem`, development builds only, and rescan at once.
- **Assets follow moves**: the file system records moves; each `Assets<T>` gives the assets inside a moved entry
  their new paths under the same handles. The open scene's entities, saved by handle, name the new paths; nothing
  loads again.
- **References rewritten as text**: scene and prefab files naming a moved path (or a path inside a moved folder) have
  those string literals rewritten, nothing else: comments, layout and the rest stay byte for byte. Literals inside
  comments, raw strings and literals with escapes are left. The open scene's history and its components holding
  paths are rewritten too; its document follows its own move.
- **Scripts are pointed at**: Luau scripts and other RON files naming a moved path are listed with their lines, never
  rewritten: a path built in code cannot be found, and rewriting code by guess could break it.
- **Packed sprites**: a sprite folder is one item. After a move, the editor gives the `--output` the next `pack` needs;
  pack settings, found through the model ([ADR 0072](0072-per-asset-pack-settings.md)), need nothing.
- **Delete asks first**, listing what still names the entries; the open scene (or a folder holding it) is refused.
- **No undo for files**, nothing changes while playing.

## Consequences

- The developer organizes the content freely, and a move keeps the game working: scenes and prefabs are rewritten,
  the open scene keeps its unsaved edits, the git diff shows only the changed paths.
- Code naming paths (Luau, Rust) is not updated: the report lists the Luau lines; Rust is not looked at.
- A moved sprite is packed back at its old place unless `pack` is given the new output: the report says so.
- A deletion is for good: only git brings back what was committed.
- Every layer is written to, the packed sprites in `target/` included.

## Rejected alternatives

- **Moving only in the game's layer, warning for the others** (the issue's first wording): a file overridden in a
  lower layer would show again at the old path, and a packed sprite in `target/` could not move at all.
- **Recording the new output path in the pack settings**: it would reopen [ADR 0072](0072-per-asset-pack-settings.md)
  (settings describe how a sprite is made, not where it goes) for a line the editor can give.
- **Rewriting scenes by parsing and writing them back**: loses comments and layout, and every file's diff.
- **Rewriting Luau**: paths are often built or passed around; a textual rewrite could change unrelated strings.
- **Undo for file changes**: moves touch several layers and rewrite files; undoing them reliably is a project of its
  own, and git already keeps the history.
- **Redirectors, collections, favorites, a reference viewer** (Unreal's): not needed by the games yet.
