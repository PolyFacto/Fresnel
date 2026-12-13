# 0075 — Prefabs edited as documents, shown under a light of the editor's

- **Status**: Accepted
- **Date**: 2026-12-13

## Context

[Issue #171](https://github.com/PolyFacto/Fresnel/issues/171): prefabs are built and tuned visually, as scenes are:
opened in the editor, changed with the scene view, the inspector and the gizmos, saved; a new empty prefab is made and
set up from nothing. The ball is to become a prefab tuned this way (its light, its glow, its physics) instead of being
spawned in code.

A prefab is already a file in the scene's form, its positions relative to the point it is placed at
([ADR 0069](0069-prefabs-copied-and-numbers-never-reused.md)). Two questions are left:

- **Numbers.** Edited, a prefab's entities are deleted and added like a scene's: numbers are never reused, and gaps
  appear. Renumbering them from 1 when saving would tidy the file.
- **Light.** A scene brings its own ambient light (the hole's night is an entity of the hole); a prefab has none.
  Opened alone, it shows under the renderer's fallback, white at the default exposure, whatever the game's exposure;
  and a dark game's lights (a torch, the ball's glow) are tuned as the dark shows them, not under a bright light.

## Decision

- **A prefab opens as the editor's document**, as a scene does: its file is loaded and spawned as a scene, its origin
  the world's. Everything that edits a scene edits it (selection, inspector, undo, gizmos, placement, copy and paste,
  New entity), saving writes it through the same path. The document knows its kind by its file's end
  (`.prefab.ron`): menus, logs and refusals name it.
- **Its numbers stay as edited**: a prefab is saved as a scene is, numbers kept, `next_entity` written when its last
  entities were removed. Placing gives its entities new numbers anyway; renumbering on save would make the history and
  the selection, kept by number, name other entities after the save's reload.
- **Its origin is the world's**, and framing the whole prefab includes it: an empty prefab shows where it will be
  placed from. A mark of its own was tried and dropped, read as a gizmo: the scene view's grid is to show the world's
  axes instead ([issue #177](https://github.com/PolyFacto/Fresnel/issues/177)).
- **It does not play**: a prefab is not a level. Play is greyed out, saying so.
- **The editor lights it** with an ambient light of its own, an entity of the edited world in no scene (never saved,
  listed or selected), chosen in View › Prefab lighting: **Neutral**, white, as bright as shows the sprites as drawn
  at the game's exposure (`AmbientLight::neutral`); or **In the dark**, none, only the prefab's lights and glows. A
  prefab holding its own ambient light is shown under it.
- **New prefab…** in the content browser writes an empty prefab into a folder, then opens it. Make prefab… (of the
  selected entities) stays.

## Consequences

- The founder builds the ball, a lantern or the cup as prefabs in the editor, with the tools that build holes.
- Saving a prefab changes what is placed from then on, never the copies already placed (ADR 0069).
- A prefab's file may show gaps in its numbers and a `next_entity`: harmless, placing renumbers.
- The light a prefab is shown under is the editor's choice, not the prefab's: the game sees the prefab under the
  scene's light, which the dark view shows best for a dark game.
- `AmbientLight::default` is the neutral light at the default exposure: unchanged for the renderer.

## Rejected alternatives

- **Renumbering from 1 when saving**: tidier files, but undo, redo and the selection after a save would act on other
  entities, or the history would have to be dropped at each save.
- **The project settings' light**: the project settings hold no light; the hole's night is an entity of the hole, and
  a light in the settings would be one more thing the game never reads.
- **A sun and a sky for the preview** (a studio light): sprites carry their own shading, an ambient light shows them as
  drawn; a sun would cast shadows the game does not have.
- **A test scene around the prefab** (opening it inside a hole): the hole's floor and lights would hide what the prefab
  holds, and the prefab would need a scene to be edited.
