# 0064 — Screen text before the game UI: the profiling overlay's font, for every build

- **Status**: Accepted
- **Date**: 2026-12-11

## Context
M6's playable hole ([issue #121](https://github.com/PolyFacto/Fresnel/issues/121)) must show the player a little
text: the par, the strokes, the result once the ball is in the cup. The game UI (`fresnel_ui`: fonts, layout,
localization, [ADR 0006](0006-egui-editor-in-house-game-ui.md), [ADR 0014](0014-localization.md)) comes after M7.
The only text the engine draws is the profiling overlay's ([ADR 0031](0031-profiling-overlay.md)): an embedded 5×7
ASCII bitmap font, drawn through the sprite shader in the window's pixels, but compiled only with the `profiling`
feature and filled only by the overlay.

## Decision
- **The overlay's drawing becomes the engine's HUD**, compiled in every build (`fresnel_render`'s `hud` module): the
  bitmap font, the quads in the window's pixels (`Hud`), and their render pass (`HudPass`, named by its user). The
  profiling overlay draws through it as before, in its own pass `render.overlay`, which it still measures.
- **A public resource, `ScreenText`**, the way `DebugLines` is one: blocks of text a presentation system writes
  (`write(text, placement, color)`, formatted in place from `format_args!`, so that rewriting it each frame
  allocates nothing) and `clear`s. Each block has a `TextPlacement`: an anchor, from (0, 0), the window's top-left
  corner, to (1, 1), the bottom-right, at which the same point of the block stands, aligning its lines too; a margin
  from the window's edges; a size, in multiples of the overlay's font pixels. Lines are cut at `\n`.
- **Drawn after the frame's image and the debug lines, under the profiling overlay**, in a pass of its own,
  `render.text`, only when there is text: not lit, tonemapped, dithered nor smoothed. It grows with the window in
  whole steps, as the overlay does, so that it stays sharp.
- **Explicitly temporary.** It is ASCII only, one font, no layout, no localization: what a prototype needs, not a
  game. Game text moves to `fresnel_ui` when it exists, and the resource goes then, unless debugging tools still use
  it. Scripts never write text ([scripting.md](../architecture/scripting.md#sandboxing-and-authority)): a game writes
  `ScreenText` from Rust, from the values its scripts keep.

## Consequences
- The prototype shows its score in every build, without the `profiling` feature.
- A release build carries the font's atlas and one more pipeline: a few kilobytes, and a pass costing nothing when
  no text is written.
- Two passes upload the same small atlas (the text's and the overlay's): about 6 KB, not worth sharing a pass whose
  timings the overlay reports on its own.

## Rejected alternatives
- **Drawing the text with sprites of glyphs, in the demo**: text in the world, lit and blurred by the
  anti-aliasing, and a font duplicated outside the engine.
- **Requiring the `profiling` feature for the text**: the founder plays the prototype as a player would, without
  the overlay's costs; and shipped builds have no `profiling`.
- **Starting `fresnel_ui` now**: fonts, layout and localization are a milestone of their own, after the editor;
  one line of score does not justify them.
