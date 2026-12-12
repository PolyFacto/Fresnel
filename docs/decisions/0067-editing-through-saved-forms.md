# 0067 — Editing through saved forms: an inspector generic over scene components, a history of component changes

- **Status**: Accepted
- **Date**: 2026-12-12

## Context
The editor's inspector, undo and save ([issue #140](https://github.com/PolyFacto/Fresnel/issues/140)) change the
components of a scene's entities. The components come from the engine's crates and from each game; the editor is a
library each game builds its own binary with ([ADR 0065](0065-editor-architecture.md)), and a game's components
must show in it without editor code. Every scene component already has a saved form
(`SceneComponent::Saved`, [ADR 0040](0040-scene-files.md)): what describes it, through `serde`, assets by path,
angles in degrees. The forms left out their fields at the default value themselves
(`#[serde(skip_serializing_if = ..)]`), so that files stay short: serialized, a white light had no color to edit.
Undo must cover every edit, the inspector's and those of placement and gizmos to come
([#141](https://github.com/PolyFacto/Fresnel/issues/141), [#142](https://github.com/PolyFacto/Fresnel/issues/142)),
and survive the scene's file reloading (each save reloads it).

## Decision
- **Components are edited as their saved form's value.** `fresnel_assets` gains `SceneValue`, a tree following
  `serde`'s data model (structs with their fields' names in declared order, enum variants, numbers with their type),
  taken from a form's `Serialize` by an in-house serializer and written back through `Serialize` as exactly the
  same text. The registry reads a component as a value (`SceneRegistry::value`), gives a blank one
  (`SceneRegistry::blank`: an in-house deserializer answering every request with zero, an empty text, an empty
  list, an enum's first variant), and `set_component` / `remove_component` change an entity's component by name
  through the same path as a scene file (the value written as RON, read by the form, inserted with its assets
  loading).
- **The writer leaves out default values, not the forms.** Forms write every field; a field files may leave out
  takes `#[serde(default)]`. `save_scene` finds each field's default by leaving it out and reading the form again:
  if it reads, the field took its default, and is left out when equal to it. Nested fields too. A blank value takes
  its fields' defaults the same way (a sprite's tint starts white, not black). Files are unchanged byte for byte:
  the format of ADR 0040 stays, only where the work is done moves.
- **The inspector picks widgets from values**: numbers dragged, `(red, green, blue)` a color picker, two to four
  numbers a vector, lists with − and +, options, nested sections; units from the field names' suffixes (`_m`,
  `_deg`, `_lm`, `_lux`, `_nits`, `_s`), which the engine already uses. **Hints** (`InspectorHints`, given in
  `EditorSettings`) refine a field where its value is not enough: a range, a slider, an asset path picked in the
  content, a unit, a drag speed. They live in the editor crate: games pay nothing for them.
- **The history records component changes.** An edit is a list of `(entity number, component name, saved form
  before, saved form after)`, `None` where the entity held no such component. Undo gives the components their values
  before, redo after, through `set_component` / `remove_component`. Entities are named by their number in the scene
  file, like the selection ([ADR 0066](0066-editor-selection-and-picking.md)): the history survives reloads. A
  gesture going on (a drag, a field typed in, the color picker until the pointer is released) adds to the last step:
  its values before stay, its values after are replaced. The history knows the step the scene was saved at: what is
  unsaved shows, and asks before being lost (closing the window, through a new `Host::close_requested`, quitting,
  opening another scene). Opening another scene starts a new history.
- **Edits survive their own save.** Saving reloads the file a moment later, which would set the edits made in
  between back to the saved values: when the open scene's file reloads, the editor makes the unsaved steps again.
- **Several entities selected** show the components they all hold; a change applies to the value it touches only,
  in each entity's own form, the rest of each kept.

## Consequences
- A game's component shows in the inspector, is undone and saved, with no editor code; hints are optional polish.
- One path for everything that changes a component by name: the scene file's. What a file can hold, the inspector
  can set, with the same checks; what the form refuses (a field of the wrong type, a value its checks reject) is
  refused and logged.
- The history holds small trees per change, not snapshots of the scene: a drag over nine entities keeps 18 values.
- Saving costs a reading of the form per field and component (microseconds each): a scene of a few hundred entities
  saves in milliseconds.
- Forms are shorter: their `is_white`, `is_zero`... predicates are gone, and a default is said once.
- Placement and gizmos record their edits as component changes too; creating and deleting entities will add entity
  changes to the history with #141.
- A field typed as a plain string cannot be told from an asset's path: without a hint, it is a text field.
- Enum variants show, but are not switched from the inspector: no scene form uses an enum yet.
- Edits undone past the last save, then replaced by new ones, cannot be made again after a reload from another
  tool: the log says so.

## Rejected alternatives
- **A reflection derive** (`#[derive(Reflect)]`, as Bevy and Fyrox do): a procedural macro crate, a second
  description of every component beside its saved form, and a game's component without it would not show.
- **`ron::Value` as the tree**: it drops struct and variant names and field order, and cannot write the form's
  exact text back.
- **Tracing types with a crate (`serde-reflection`)**: a new dependency for what two small in-house adapters do;
  and the default values of skipped fields still could not be seen.
- **Commands per edit kind** (a "set position" command, a "set color" command...): every tool would define its own
  undo, game components included; component changes undo any of them.
- **Snapshots of the whole scene's text per step**: simple, but a drag would keep a copy of the file per step, and
  undo would reload the scene, re-spawning what did not change.
- **Saving by patching the file's text** (keeping comments and hand formatting): a RON editor of its own, fragile,
  for files the editor now writes; the test kit's hole was converted once to the engine's form instead.
