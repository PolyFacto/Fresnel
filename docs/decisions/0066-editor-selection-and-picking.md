# 0066 — Editor selection: picking at the pixel from an id layer, outlined from a mask, kept by scene number

- **Status**: Accepted; in the entity list, Shift selects a range instead of adding an entity ([issue #174](https://github.com/PolyFacto/Fresnel/issues/174))
- **Date**: 2026-12-12

## Context
The editor needs to select what it edits ([issue #139](https://github.com/PolyFacto/Fresnel/issues/139)): click
something in the scene view, or pick it in the list of the scene's entities. Sprites are pre-rendered images with
transparent areas: a lantern's quad covers far more than the lantern, and a click between its bars must reach the
felt behind it. Several sprites overlap at every pixel of an isometric scene, and the depth that decides which one
shows is computed per pixel, from the packed sprites' depth layers. Entities that draw nothing (lights, trigger
zones, a point where the ball is put) must be selectable too. The selected entities must show in the view.

## Decision
- **An id layer, in the editor only.** When the editor draws its scene (`Renderer::render_ui`) and picks
  something, the renderer draws the frame's sprites a second time into an `R32Uint` image the size of the
  scene view, each pixel keeping the index of the entity whose sprite shows there, plus one (0: none). It uses the
  sprite shader's own coverage test and per-pixel depth, against a depth buffer of its own, so that it shows what
  the picture shows. It is drawn without the temporal anti-aliasing's jitter: the ids stay still from frame to
  frame, where the picture settles. The sprites' entities come from the draw order the sprite list already sorts by
  (`SpriteList::entity_indices`), read through a storage buffer by `@builtin(instance_index)`. A game never builds
  it: it is made on the editor's first `render_ui`, and the G-buffer pass, its pipelines and its shaders' outputs
  are untouched.
- **Picks read the id layer back.** The editor asks for an area of the view (a pixel for a click, a box for a
  drag: `SceneSelection::pick`); the renderer copies it into a buffer mapped once the frame is done, and gives the
  entities found a few frames later (`Renderer::take_picked`), without anyone waiting. One pick is on its way at a
  time: a new one replaces it.
- **The outline is drawn around a selection mask.** While something is selected, the sprites are drawn again,
  the same way but without a depth test, into an `R8Uint` mask: 1 wherever a selected entity's sprite covers the
  pixel (a bit per entity index in a storage buffer), hidden or not. A screen pass blends an orange outline, 2
  pixels wide, over the scene's image around the mask. The id layer was first used for this: neighbouring tiles
  touching at the same depth share their edge pixels unevenly through the depth test, which hatched the outline
  along those edges.
- **Icons for entities that draw nothing**, drawn by the editor over the view with egui's painter, as shapes (egui's
  default fonts hold no symbols), picked on the CPU before the id layer: a bulb for a point light, a sun, the sky
  over the ground for the ambient light, a dashed square for a trigger zone, a page for a script, a cross for a
  point. An entity standing nowhere (the ambient light) has its icon in a row along the view's top edge.
- **The selection is kept by scene number**, the entity's number in its scene file, not by `Entity`: it survives
  the scene's reloads and saves. It is the editor's state, not the world's; the scene view and the entity list
  share it.
- **Interaction**: in the scene view, a click replaces the selection, Ctrl toggles, Shift adds; a drag with the left
  button picks what shows within a box; Escape selects nothing; F frames the selection, or the scene when nothing is
  selected. The entity list shows each entity's number, what it is (its sprite's name, its light, its zone, its
  script) and its tags, filtered by text over those and its components' names (`SceneRegistry::names_of`); a double
  click frames it.
- **A list selects ranges** ([issue #174](https://github.com/PolyFacto/Fresnel/issues/174), amending the first rule, where Shift added in the list too): a click or a
  Ctrl+click in the entity list sets an anchor; Shift+click selects every row from the anchor to the one clicked, in
  the order shown (filtered or not), Ctrl+Shift+click adds them. The content browser's tiles follow the same rule:
  in a list, the rows' order makes a range meaningful, as in a file manager, Unreal's outliner or Blender's; the
  scene view has no such order and keeps Shift adding. An entity selected from the view becomes the anchor.

## Consequences
- What is picked is exactly what shows: transparency, per-pixel depth, the nearest sprite. A box picks what shows
  within it, not what lies hidden behind.
- While something is selected, the editor draws its sprites once more into the mask (1 byte per pixel); on the
  frame of a pick, once more into the id layer (an id and a depth, 8 bytes per pixel); the sprites' entities take
  4 bytes per sprite. Nothing changes for games.
- A pick answers a few frames late (tens of milliseconds): unnoticeable on a click.
- The outline shows the whole selected sprite, the parts hidden behind others included: what is selected is found
  even when it stands behind a wall. An entity hidden entirely behind another cannot be clicked; the list selects
  it.
- Gizmos ([issue #142](https://github.com/PolyFacto/Fresnel/issues/142)) will take a drag starting on a handle
  before the box.

## Rejected alternatives
- **Writing the id from the G-buffer pass itself** (a fifth target), as first proposed in the issue: the game's
  G-buffer pipelines and shader outputs would change, or be doubled for the editor; and the ids would move with
  the temporal anti-aliasing's jitter, making the outline shimmer.
- **Picking on the CPU against the sprites' quads**: a click between a lantern's bars would select the lantern.
  Testing the sprite's alpha on the CPU would need the packed pages' pixels in memory and the per-pixel depth
  rebuilt there.
- **Waiting for the GPU on each click**: stalls the editor for a frame or more for a result that can arrive late.
- **An outline drawn around the sprite's quad** by egui: a rectangle far larger than the object, which tells
  nothing of its shape.
- **Emoji icons**: egui's `monochrome_emoji_fonts` feature adds a font of about a megabyte for six symbols that
  shapes draw as well.
