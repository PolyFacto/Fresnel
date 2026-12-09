# 0040 — Scene files: `.scene.ron`, entities by stable number, components by registered name, updated in place on reload

- **Status**: Accepted
- **Date**: 2026-12-09

## Context
Scenes are RON files that the editor, Claude and the founder all read and write, tracked in git
([ADR 0010](0010-scene-format.md), [issue #61](https://github.com/PolyFacto/Fresnel/issues/61)). They are the first
files whose type the engine must tell from their name. Their components come from several crates (`Position` from
`fresnel_app`, sprites from `fresnel_render`) and from each game; they name assets, which the engine holds as
handles. A file saved by the editor must show in git only what changed, and in development builds a scene saved
while the game runs must change on screen ([ADR 0035](0035-hot-reload.md)) without breaking the game's references
to its entities.

## Decision
- **Double extension: `village.scene.ron`**, and later `sword.prefab.ron`. The type reads in the name and picks the
  loader; every tool still sees RON (syntax highlighting, GitHub diffs) without any setup. Cooked binary files of
  release builds get extensions of their own. `project.ron` keeps its name: one file at a fixed place
  ([ADR 0036](0036-project-settings.md)).
- **The file**: `(entities: { 1: (Position: (2.0, 3.0, 0.0), Sprite: (..)), 2: (..) })`. Each entity has a
  **number**, unique in its file and kept for the file's whole life; each component is named by its **scene name**,
  not by its Rust type, so code can be renamed freely. A component's value is its **saved form**: assets by
  virtual path, angles in degrees, only what describes the scene (an animation's current time is not written).
  A field left out takes its default; a field the form does not have is an error with its line and column.
- **Components opt in** through the `SceneComponent` trait of `fresnel_assets` (name, saved form, conversions
  both ways, the conversions reaching the asset stores), and are made known to scenes in the `SceneRegistry`
  resource. The engine registers `Position`, `Sprite` and `AnimatedSprite` with the renderer's systems; a game
  registers its own. `fresnel_app` therefore depends on `fresnel_assets` (which depends on no presentation crate:
  a headless server still builds), and `glam`'s `serde` feature writes vectors as `(2.0, 3.0, 0.0)`.
- **Loading in two steps**: a `Scene` is an asset, read in the background, its structure checked (RON, each entity
  and each component of an entity once); the `SceneSpawner` resource then reads its components through the
  registry and spawns its entities on the main thread, **all or nothing**. Every problem is logged with its line,
  column, entity number and component; a scene with a problem spawns nothing.
- **Saving is deterministic**: `save_scene` writes the entities by number, their registered components by name,
  fields in their declared order, fields at their default left out, four spaces of indentation. A file in that
  form, loaded and saved again, is unchanged; a file written another way (by hand) is saved in that form.
  Comments are not kept. Headings are rounded to a thousandth of a degree: through radians, 7.5° would come back as
  7.5000005°.
- **Hot reload updates in place, by number**: entities still in the file keep their `Entity` and get the file's
  registered components (others removed); entities no longer in it are despawned; new numbers are spawned; an
  entity the game despawned is spawned again. Components the registry does not know (added by gameplay) are left
  as they are. A file that cannot be read leaves the world as it was.
- `AnimatedSprite` keeps naming its animation with a `&'static str`: names read from files are kept for the whole
  run, once per distinct name.

## Consequences
- A scene reads like what it describes, and git diffs of saved scenes show only real changes.
- Game code can hold the entities of a scene (`SceneSpawner::entity`) across reloads.
- Each scene component writes its saved form and two small conversions by hand: a few lines per component. A
  derive macro would need a procedural macro crate: to reconsider if this boilerplate grows.
- Comments written in a scene file are lost when the engine saves it (the editor, M7).
- Numbers are the base for references between entities (a parent, a door's key), to come with the features that
  need them, and for prefabs.

## Rejected alternatives
- **Extensions of our own (`village.scene`)**: associating files with the editor is simpler, but every text editor,
  `.gitattributes` and GitHub would have to be told it is RON.
- **Entities as a list, without numbers**: removing one renumbers the others, diffs show every later entity changed,
  and nothing could refer to an entity.
- **Components named by their Rust type**: renaming a type in the code would break every scene.
- **Reading the components in the background**: the registry is a resource of the world, which loading jobs do not
  reach; reading a scene's components on the main thread costs microseconds per entity.
- **Despawning and spawning everything on reload**: every reference the game holds to a scene entity would break at
  each save.
- **Saving every field, defaults included**: longer files, harder to read and to write by hand.
