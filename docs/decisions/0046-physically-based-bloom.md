# 0046 — Physically based bloom: a chain of half-size levels without a threshold, blended before tonemapping

- **Status**: Accepted; the bloom's `resolution` and `is_enabled` superseded by [0051](0051-quality-presets.md),
  `RenderQuality`'s `bloom`; its `intensity` by [0080](0080-volumes-and-post-processing.md), set by volumes
- **Date**: 2026-12-09

## Context
A real lens spreads a little of every point's light around it: what is far brighter than white (a fire, emission,
polished metal catching a light) shows a soft glow. The light buffer holds that brightness
([ADR 0043](0043-deferred-lighting-and-light-units.md)) and the tonemapper rolls it off
([ADR 0045](0045-tonemapping-and-dithering.md)), but nothing spreads it: a fire's core stops at its edge
([issue #80](https://github.com/PolyFacto/Fresnel/issues/80)).

Constraints: the glow must keep its size on the screen at every resolution (the camera shows the same world at
1080p and 4K, [rendering.md](../architecture/rendering.md#camera)); small bright things moving (a character's
emissive eyes, a highlight sliding over a metal ball) must not flicker; the quality presets (#81) need a cheaper
path for the Low tier ([ADR 0011](0011-hardware-targets.md)).

## Decision
- **Jimenez's bloom** ("Next Generation Post Processing in Call of Duty: Advanced Warfare", 2014), between the
  lighting and the output (`render.bloom`):
  1. **Down**: the light buffer brought to a chain of levels, each half the size of the one before, by his 13
     samples (every texel of 6×6 counted, nothing skipped). The first step reads those 36 texels of the light
     buffer one by one, with the 13 samples' weights, and **weights each by `1 / (1 + luminance)`** (Karis's
     average, per texel): a texel far brighter than all around it spreads no more than one about as bright as
     white, so a highlight thinner than a pixel, landing on a pixel's center or not as it moves, does not
     flicker.
  2. **Up**: from the coarsest, each level blurred by a 3×3 tent filter and added to the finer one, by the GPU's
     blending: the finest level ends up holding the sum of every level.
  3. **Blend**: the output mixes, before tonemapping, `light × (1 − intensity) + average of the levels ×
     intensity`. **No threshold**: every pixel spreads the same share; only light much brighter than white leaves
     a visible glow. Each level keeps the image's energy, so their average does: light is moved, never added.
- **The tent filter in four samples**, half a texel off its center, each blending four texels: exactly the tent's
  1-2-1 weights on a texel's center, as smooth between them. At full resolution in the output, nine samples cost
  0.021 ms at 1280×800 on the reference GPU, four 0.005 ms.
- **A `Bloom` resource**, like `LightCulling`: `intensity` (default 0.08, chosen by the founder in the test scene
  demo: 0.04 barely shows, 0.16 starts to veil the whole image), `levels` (6: the coarsest is 64 times smaller
  than the screen), `resolution` (`Half` or `Quarter`, which the founder finds good enough for the Low preset),
  `is_enabled`. Levels are counted from the screen: the glow keeps its size at every resolution, and a quarter
  resolution starts one level further and reaches as far. Off, or at an intensity of 0, no pass runs.
- **`Quarter`'s first step**: the 4×4 texels of a pixel, alike, each weighted by Karis's average. The 13 samples
  spaced for a halving would skip texels at a quarter and flicker.
- **Levels in the light buffer's format** (`Rg11b10Ufloat`, blendable): one texture with a mip per level, 2.8 MB
  at 1080p. Each step learns the size of the level it draws into from a small uniform, since a mip's rounded-down
  size cannot be told from the level it reads.
- **One GPU zone, `render.bloom`**, from the start of the first step to the end of the last
  (`GpuTimer::span_pass`): 2 × levels − 1 passes would otherwise fill the timer's sixteen.
- **A debug view, `Bloom`**: the average of the levels alone, tonemapped.

## Consequences
- Fires, emission and bright highlights glow softly. Each game sets its own intensity; post-processing volumes will
  set it per place.
- Everything shown blooms a little, the `ClearColor` included: a bright background spreads over the sprites before
  it, as through a lens.
- Cost on the reference GPU ([performance.md](../performance.md#bloom-80-december-2026)): about 0.065 ms at 1080p
  and 0.2 ms at 4K at `Half`, 0.027 and 0.067 ms at `Quarter`, plus 0.005 to 0.05 ms of blending in the output.
  The GPUs of [ADR 0011](0011-hardware-targets.md), about a twentieth of it, would pay around 1.5 ms at 1080p at
  `Half`, under half that at `Quarter`: the Low preset's choice, to confirm on the hardware.
- `Quarter` loses the tightest glow: a highlight of a few pixels blooms less.
- A firefly spreads less light than it holds: a highlight of a pixel or two on polished metal glows about as much as
  a white pixel, however bright it is; wide bright areas (a fire, emissive eyes) glow fully. That is the price of
  not flickering. Specular anti-aliasing (widening a highlight thinner than a pixel over it) would let such
  highlights bloom without flickering.

## Rejected alternatives
- **Karis's average per box of four samples**, as Jimenez does it: a highlight thinner than a pixel falls into every
  box of the pixels around it, which then weigh alike; nothing is held back. Measured in the test scene, the
  cursor's light moving two pixels at a time past the metal ball: the glow around the ball jumped by 15 % at one
  position in four; per texel, it changes by less than 1 % from one position to the next, for 0.015 ms more at
  1080p and 0.05 ms at 4K.
- **A brightness threshold** (only what exceeds a level blooms): its edge pops in and out as brightness crosses
  it, the glow's energy comes from nowhere, and the threshold is one more number to tune per scene.
- **The sum of the levels without their average** (as some tutorials do): the glow's strength would depend on the
  number of levels, and the light it adds would not be taken from anywhere.
- **The first level at a fixed size** (512 texels high, whatever the screen): a screen of 2160 pixels brought down
  four times in one step skips texels and flickers.
- **A Gaussian blur in two passes per level** (separable): twice the passes, for a glow the chain of levels already
  spreads.
- **A compute shader**: `Rg11b10Ufloat` cannot be written as a storage texture without a GPU feature the minimum
  targets lack; render passes need nothing.
- **Nine samples for the tent filter**: 0.016 ms more at 1280×800 in the output for a difference not seen.
