# 0076 — Silhouettes of what shows through: a mask against the G-buffer's depth, an outline and a faint fill

- **Status**: Accepted
- **Date**: 2026-12-13

## Context

[Issue #164](https://github.com/PolyFacto/Fresnel/issues/164), found while doing #134: the kit's tree stands inside
the mini golf hole's last bend and hides part of the lane to the cup; the ball rolls behind it and disappears. The
player must always see the ball. A tree, a lantern post, a rail or a tall piece may stand between it and the camera,
which never turns ([ADR 0055](0055-first-game-mini-golf-in-the-dark.md)).

Two answers are common: show what is hidden through what hides it (a silhouette), or make what hides it fade. The
founder chose, between a flat shape, an outline alone, dithering and an outline with a fill, **an outline with a faint
fill**, and **the silhouette alone**, without fading.

## Decision

- **A component, `ShowsThrough { color }`** (`fresnel_render`), on the entities to show through: the game picks
  them (the ball, later a character), not the engine. Saved in scenes (`ShowsThrough: (color: ...)`, white left out),
  seen by scripts (`ShowsThrough[ball].color`). It acts on the entity's sprite or animated sprite.
- **The sprite list carries each sprite's color** (`render.sprites`, gathered with the sprite, 4 bytes a sprite in
  draw order, 8-bit linear and an opaque alpha, 0 for none); empty, and nothing runs, when no entity shows through.
- **A mask after the G-buffer** (`render.silhouettes.mask`, `Rgba8Unorm`): the frame's sprites drawn again through a
  layer of sprites (`sprite_layer.rs`, the editor's picking layers' machinery, made shared), every quad but those
  showing through collapsed to a point in the vertex shader. Each pixel they cover holds their color, and whether it
  lies behind what the G-buffer's depth shows there by more than 5 mm (hidden) or not (shown).
  - **Drawn without the jitter** of the temporal anti-aliasing, as the picking layers are, so that silhouettes stay
    still where the picture settles.
  - **Compared where the G-buffer sampled**: a packed sprite's depth is read at its point the jittered G-buffer holds
    at that pixel (the texture coordinates moved by the jitter through their derivatives), so that a sprite is never
    hidden by itself where its depth varies within a pixel (a ball's edge). The margin then only covers rounding,
    far less than a golf ball's radius (21 mm): a rail in front of the ball hides it.
- **The silhouettes after the frame's image** (`render.silhouettes`), after the anti-aliasing and the debug lines,
  under the screen text and the profiling overlay: over each hidden pixel the color at 35 %, around the hidden part an
  outline 2 pixels wide at full color, nothing over the part that shows. Neither lit, exposed, tonemapped nor smoothed:
  it reads in the dark as the editor's selection outline does.
  - **Only around the sprites showing through**: a scissor around their quads, projected on the CPU, grown by the
    outline. Over the whole screen, the outline's search cost 0.109 ms at 1080p, as much as the temporal
    anti-aliasing; around the ball, 0.004 ms.
- **The editor's selection outline and the silhouettes share their pass** (`mask_overlay.rs`: a screen triangle
  reading one mask, blended over the image, over an area or all of it).

## Consequences

- A game marks what must stay visible with one component; nothing changes, and nothing is paid, without it.
- The silhouette shows through every sprite in front, whatever its size (a wall as well as a post): it never depends on
  the scenery.
- What hides the ball stays as it is: a tree still hides what lies behind it but the ball.
- The fill and the outline are the engine's (35 %, 2 pixels), the color each entity's. A game wanting another look
  needs a change of the engine.
- Cost on the reference machine, 1080p, the ball behind the tree: the mask 0.002 ms, the silhouettes 0.004 ms. The
  mask image costs 4 bytes a pixel (8 MB at 1080p), made the first frame something shows through.
- The edge where what hides the ball meets its visible part follows the G-buffer, jittered: it may move by a pixel
  from frame to frame. The ball's own outline does not.

## Rejected alternatives

- **Fading what hides the ball** (the tree turning see-through near it): it needs every sprite to know where the ball
  is and to dither or blend in the G-buffer, and a large occluder (a wall) would fade a large part of the scene. Turned
  down by the founder for now; it can come on top of the silhouette if the game asks for it.
- **The silhouette over the whole screen without a scissor**: measured at 0.109 ms at 1080p for a few pixels of
  silhouette.
- **Comparing against the G-buffer's depth with a wide margin** (2 cm) instead of at the jittered point: a margin
  wide enough for a sprite's depth varying within a pixel is about a golf ball's radius, and a rail in front of the
  ball would no longer hide it.
- **The mask drawn with the jitter**, to compare exactly where the G-buffer sampled: the silhouette's edge would move
  by a pixel each frame, shimmering, as the editor's outline would have ([ADR 0066](0066-editor-selection-and-picking.md)).
- **Blending the silhouettes into the light before the temporal anti-aliasing**, for smoothed edges: their color would
  be exposed, bloomed and tonemapped, and, without motion of their own, trail behind a moving ball.
- **Drawing only the sprites showing through, one draw call each**: it needs each sprite's batch and its color per
  draw; collapsing the other quads in the vertex shader reuses the frame's batches as they are, for the cost of their
  vertices.
