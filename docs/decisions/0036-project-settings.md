# 0036 — Project settings: one RON file next to the content, angles in degrees, unknown fields refused

- **Status**: Accepted
- **Date**: 2026-12-09

## Context
The engine and the asset tools must agree on a few values per game: the camera angle (sprites are rendered in
Blender at the angle the game shows them), the number of directions each sprite is rendered from, and the sprites'
pixels per meter. If each side kept its own copy, they would end up disagreeing, and the sprites would be drawn at
the wrong angle or the wrong size, with nothing to say so ([issue #57](https://github.com/PolyFacto/Fresnel/issues/57)).
Configs are RON files read through `serde` ([ADR 0010](0010-scene-format.md), [ADR 0003](0003-dependency-policy.md)).

## Decision
- **One file per game, `project.ron`, at the root of the game's repository, next to its content directory, not in
  it.** The engine reads it from disk (`ProjectSettings::load`), never through the virtual file system. A mod
  therefore cannot change the angle the game's sprites were rendered at: the settings describe how the content was
  made, they are not content.
- **`ProjectSettings` lives in `fresnel_assets`**, which the tools and a headless server can use without the
  renderer. `fresnel_render` turns it into a camera (`Camera::for_project`), and its default camera is the default
  project's.
- **Angles are written in degrees** in the file (`camera_elevation_deg: 30.0`), where people and Blender read them,
  and held in radians in the engine, like every angle of the engine.
- **A field the settings do not have is an error**, with its line and column: a misspelled setting would
  otherwise be ignored, and its default taken without a word.
- **A setting left out takes its default value, with a warning** naming it and the value used. An empty file
  (`()`) is valid.
- **Values out of their range are errors** naming the setting: an elevation outside 0–90°, a yaw that is not a
  number, no sprite direction, pixels per meter not above 0.
- Defaults: 2:1 dimetric (30° down, facing +X+Y, the engine's former default angle), 8 directions, 64 pixels per
  meter.
- The settings are read once, at startup: changing the angle means rendering the sprites again, so they do not
  reload while the game runs.

## Consequences
- One place to change a game's angle; the tools pass the same values to Blender
  ([issue #58](https://github.com/PolyFacto/Fresnel/issues/58)).
- A typing mistake in the file stops the game at startup with a message naming the file, the line and the field,
  rather than drawing it wrong.
- The game passes the file's path: shipped games carry `project.ron` next to their content, until release builds
  cook it with the rest.
- `serde` and `ron`, already on the allowlist, join the workspace.

## Rejected alternatives
- **The file in the content, read through the virtual file system**: mods could override it, and every sprite of
  the game would then be drawn at an angle it was not rendered at.
- **Angles in radians in the file**: 0.5235988 says less than 30 to the person choosing the angle.
- **Unknown fields ignored**: a misspelled setting would silently take its default.
- **Missing fields refused**: every file would have to spell out every setting, and adding a setting to the engine
  would break every game's file.
- **Preset names (`Dimetric`, `Isometric`) in the file**: two ways to write the same angle; the engine's presets
  stay in code, and the file's comments can name them.
