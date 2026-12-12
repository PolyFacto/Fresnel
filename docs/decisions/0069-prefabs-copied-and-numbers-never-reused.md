# 0069 — Prefabs in the scene's form, placed as copies; entity numbers never reused

- **Status**: Accepted
- **Date**: 2026-12-12

## Context
Placement ([issue #141](https://github.com/PolyFacto/Fresnel/issues/141)) builds a hole with the mouse alone from the
test kit's pieces: a piece follows the cursor, a click places it, copies are pasted from scene to scene. The editor
so far only changed the components of entities the file already had ([ADR 0067](0067-editing-through-saved-forms.md)):
it now adds and removes entities, which raises three questions.

- **What a placeable thing is.** A kit piece is one entity (sprite, collision, turn), but a lantern is two (its post,
  and the torch's light 0.575 m above it, with the zone the ball lights it through) and the cup three (the piece, the
  trigger zone, the flag's light). [ADR 0010](0010-scene-format.md) announced `*.prefab.ron` without a form.
- **Copy or link.** A placed prefab could stay linked to its file (changing the prefab changes every hole) or be
  copied into the scene. A link needs instances in the scene format, overrides per field, nesting rules, and the
  editor to show which values are the prefab's.
- **Numbers.** Entities are named by numbers that are never reused ([ADR 0040](0040-scene-files.md)), so that what
  refers to one keeps meaning it. A scene whose last entities were deleted, saved, then edited again would give their
  numbers to new entities: the file alone cannot tell.

## Decision
- **A prefab is a file in the scene's form**, `prefabs/<name>.prefab.ron`: `(entities: {1: (...), 2: (...)})`, read
  and written by the scene registry without a world (`read_entities`, `write_entities`). Positions are relative to
  the point the prefab is placed at; turning it turns them, and each entity's `Turn`, and a trigger zone's size.
  Edit › Make prefab writes the selected entities around the first one's position.
- **Placed prefabs are copies.** Placing writes the prefab's entities into the scene, with new numbers; the scene
  does not know a prefab made them. What is shared between holes is already shared by path: sprites, collisions,
  scripts.
- **Numbers are never reused.** The spawner keeps, per scene, the lowest number none of its entities ever had
  (`first_unused`): in the file, spawned since, or despawned. New entities take numbers from it. The saved file
  writes `next_entity: N` only when the last numbers were removed (`N` past the last entity's number plus one), so
  every file written so far keeps its form, and a file without it means the number after its last entity.
- **Entities are added and removed by number**, through the spawner (`spawn_scene_entity`, `despawn_scene_entity`);
  the history records an entity's components before and after (none: not there), so that undoing a deletion brings
  the entities back under their numbers, and reloads make unsaved additions again as they make unsaved changes.
- **Copies go through the system's clipboard** as a prefab's text: Ctrl+C and Ctrl+V arrive as egui's copy and paste
  events, and a copy pastes in another scene, or another editor.
- **Thumbnails** are a texture of the world's assets drawn by the UI (`UiTexture::Texture`): a sprite's albedo,
  straight alpha premultiplied by the UI shader, its first frame facing the camera.

## Consequences
- A hole is built from prefabs, saved, and plays: the prefab's entities are ordinary scene entities, which the
  inspector edits one by one (a torch's range in one lantern only).
- Changing a prefab's file does not change the holes built with it: a fix to the lantern is made in each hole (or
  the hole rebuilt). Pieces whose look changes are fixed by their sprite, shared by path, which is the common case.
- `next_entity` appears in a file only after deleting its last entities; reading files without it is unchanged.
- The clipboard holds RON text: a paste of anything else is refused with a message, nothing changes.

## Alternatives considered
- **Prefabs linked to their file** (instances with overrides): rejected for now, as above; the format can add an
  instance entry later without changing copies.
- **A prefab format of its own** (a root entity, children): rejected; the scene's form already says entities and
  components by name, and a prefab read by the scene's code cannot drift from it.
- **Numbers reused from the highest alive**: rejected; a number deleted then reused would make a reference to the
  old entity name a new one.
- **An internal clipboard**: rejected; egui-winit turns Ctrl+C and Ctrl+V into clipboard events, and text pastes
  across scenes and editors for free.
