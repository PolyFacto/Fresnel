# 0054 — Shadows of hidden casters: one hidden layer, peeled at the shadows' resolution

- **Status**: Accepted
- **Date**: 2026-12-10

## Context
Screen-space shadows ([ADR 0052](0052-screen-space-shadows.md), [ADR 0053](0053-shadow-pass.md)) only know what the
screen shows. A caster hidden behind something nearer the camera casts nothing for as long as it stays hidden. In
an isometric game this happens all the time ([issue #108](https://github.com/PolyFacto/Fresnel/issues/108)):

- in the shadows bench, the walking model passing in front of a pillar cut a corner out of the pillar's shadow on
  the floor;
- in the showcase, the model standing in front of a brazier cut its bowl's shadow, the whole ring of shadow around
  the brazier's foot, in two: between the halves, a wedge of floor lit by the fire, below the model.

ADR 0052 recorded the limit; in practice it shows far more than expected. Any fix must keep within the shadows'
budget: the Low preset already costs about 3 ms on the minimum tier, against 2 ms aimed at (ADR 0053).

## Decision
- **One hidden layer**: for each pixel of the shadows, the **nearest surface behind what the screen shows** there,
  its front and its back, which the march tests at each step besides what the screen shows. A pillar hidden by a
  character still casts its shadow.
- **Found by depth peeling, at the shadows' resolution**: a sixth pass of the shadows, `hidden`, after their depth
  pass, draws the frame's sprites again (the sprites' vertex shader and batches, fragment shaders of its own,
  `shaders/shadow_hidden.wgsl`) into an `Rg32Float` image with a depth buffer of its own, keeping the nearest. A
  sprite's pixel is discarded unless it lies behind the **back** of what the screen shows there (the depth pass's
  conservative back) by more than 3 cm, the depth's own roughness: a surface counts as hidden only when it is not
  part of what the screen shows. Packed sprites give their depth and thickness from their depth layers, plain
  sprites lie flat at their anchor's depth, `Shadows::thickness_m` thick, as in the G-buffer.
- **The march reads the hidden layer only behind what the screen shows**: a step in front of it cannot lie inside
  something behind it. Most steps stand in front of the scene, towards the light: the second read is rare.
- **In every preset, Low included** (the founder's choice): the cut shadows show in every isometric scene, and a
  single layer at Low would need another setting in `ShadowQuality`.

## Consequences
- A caster hidden behind one nearer sprite casts its whole shadow; no new grain, flicker or false shadow (checked
  by showing only the shadows the hidden layer adds: they appeared only where a hidden caster's shadow was cut).
- On the reference GPU, the shadows cost about **+0.015 ms at 1080p** from Low to High (0.14 → 0.15 ms at Low in the
  bench), +0.1 to 0.15 ms at Ultra (full resolution), +0.07 to 0.1 ms at 4K at half resolution
  ([performance.md](../performance.md#hidden-layer-108-december-2026)). On the minimum tier, by estimate, +0.3 to
  0.6 ms at 1080p at Low. The cost grows with the sprites on screen: the pass draws them all again.
- GPU memory: 12 bytes more per pixel of the shadows (the hidden layer and its depth buffer), 64 in all: 33 MB at
  1080p at half resolution.
- **Limits**: one layer only. Three surfaces stacked (a character in front of a barrel in front of a pillar) still
  lose the farthest's shadow where the nearer two overlap. Casters out of the screen still cast nothing, and a
  hidden surface covering less than a pixel of the shadows may be missed (the pass samples each at its center).
- Amends ADR 0052's "what the camera does not see casts nothing": it now means what lies out of the screen, or
  behind two nearer surfaces.

## Rejected alternatives
- **Peeling at the screen's resolution, then gathered by the depth pass**, as the issue first proposed: four times
  the pixels drawn, and a gathering step, while the march reads at the shadows' resolution anyway. Measured through
  Ultra, whose shadows are at the screen's resolution: the layer costs there seven to ten times what it costs at
  half resolution.
- **More than one hidden layer**: each layer draws the sprites once more; one covers the case seen in play (a
  character in front of scenery). To reconsider if a game stacks its casters.
- **The four depths packed in one texture**, read once per step: it would need a pass copying them, for a second read
  that only the rare steps behind the scene make.
- **A single layer at Low**: see the decision.
