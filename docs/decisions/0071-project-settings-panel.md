# 0071 — Project settings panel: a copy of the file edited, saved as written by hand, read when the project opens

- **Status**: Accepted
- **Date**: 2026-12-12

## Context
A game's project settings (`project.ron`, [ADR 0036](0036-project-settings.md)) are edited in the editor rather than
in a text file ([issue #145](https://github.com/PolyFacto/Fresnel/issues/145)). They describe how the content was
made: the camera angle, the directions and the size every sprite was rendered at in Blender. The engine reads them
once, at startup, and the file holds comments a person wrote, including the command its sprites are rendered with.

Three questions:

- **What the panel edits.** The settings the engine holds are in radians and already checked; the file's are in
  degrees, and the panel must be able to hold a value the checks refuse, to say why.
- **How the file is written.** RON's writer drops comments; a file kept by hand has some, above the settings and
  beside them.
- **When a change takes effect.** Drawing the scene at a new angle before its sprites are rendered again would show
  every sprite at an angle it was not rendered at.

## Decision
- **`ProjectFile` (`fresnel_assets`) holds the settings as the file writes them**: degrees, every setting given,
  any value. `ProjectFile::read` reads the file without checking ranges, `problem(setting)` names a setting's
  problem with the checks loading makes, `settings()` gives the engine's `ProjectSettings` or the first problem, and
  `save` writes the file. `ProjectSettings::load` is `read` then `settings`: loading and the panel cannot disagree.
- **Each setting's meaning lives once**, in `Setting::meaning`: the comment written above it in the file, and the
  panel's tooltip.
- **Saving writes the file as it is written by hand**: the comment lines heading the file are kept, then
  `ProjectSettings(` and each setting under its meaning as a comment, numbers with their decimal point (`30.0`).
  Comments within the parentheses are not kept. A value out of range is never written.
- **The panel edits a copy** (`ProjectEdit`), opened from File › Project settings… when the game's editor binary
  gives the file (`EditorSettings::project_file`). Angles are sliders over what suits them, but any value can be
  typed: a refused value shows its reason under its widget, and Save waits for every value to be valid. Cancel,
  Escape or a click beside the panel drops the changes.
- **Nothing changes in the editor's world**: the scene view keeps the angle it opened with, and the renderer the
  sprites' size. Any change warns, in the panel and in the log once saved, that every sprite must be rendered again
  with `fresnel_tools render … --project <file>`, and that the game and the editor read the settings when they open.

## Consequences
- The founder changes a game's angle without typing RON, and cannot save a value the game would refuse at startup.
- A hand-written comment beside a setting is replaced by the setting's meaning on the next save; the heading, where
  the files of the repository keep their explanations, stays.
- Seeing a new angle means rendering the sprites, then opening the editor again. Trying angles live waits for the
  greybox primitives ([roadmap](../roadmap.md), Later).

## Rejected alternatives
- **Editing the numbers in place in the file's text**, keeping every comment: it needs the place of each value in the
  text, which RON's reader does not give, and the settings left out of a file would still have to be added somewhere.
  Four settings and a heading do not justify a text editor's machinery.
- **Applying the settings at once to the scene view**: the sprites would be drawn at an angle and a size they were
  not rendered at, the very mistake ADR 0036 prevents.
- **Clamping the widgets to the accepted values**: a value typed out of range would silently become another; the
  panel says why it is refused instead, as loading would.
- **Holding the panel's values in `ProjectSettings`**: radians turned back into degrees come out as 29.999998, and a
  value out of range could not be held to be explained.
