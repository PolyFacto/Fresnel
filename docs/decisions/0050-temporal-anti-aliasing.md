# 0050 — Temporal anti-aliasing by default

- **Status**: Accepted; the resolve amended on 2026-12-14 ([Amendment](#amendment-2026-12-14-issue-228))
- **Date**: 2026-12-10

## Context
[ADR 0047](0047-anti-aliasing.md) chose SMAA by default and FXAA for the Low preset, and found that most of what
flickers as the camera moves is not the sprites' silhouettes but the detail a texel wide inside them (a pillar's
flutes, a barrel's staves, the floor's joints) and the highlights of polished metal, thinner than a pixel: edge
anti-aliasing never sees them. Mipmaps ([ADR 0048](0048-sprite-mipmaps.md)) and supersampled renders
([ADR 0049](0049-supersampled-sprite-renders.md)) steadied the detail but could not stop it pulsing at a texel per
pixel with a camera moving less than a pixel. TAA was left out of ADR 0047, the founder wary of its blur and of
trails behind moving and animated sprites, to be judged in the demo once the mipmaps were in
([issue #94](https://github.com/PolyFacto/Fresnel/issues/94)).

Constraints: the G-buffer's four color targets already took the 32 bytes a pixel every GPU draws into at once
(`max_color_attachment_bytes_per_sample`); sprites move smoothly between ticks
([ADR 0030](0030-smooth-camera-motion.md)), so their motion is known; animated sprites switch frames, which no
motion describes.

The founder judged it in the test scene demo, the camera drifting, the model walking and the cursor's light moving:
no more flickering, no trail seen.

## Decision
- **`AntiAliasing::Taa`, the default** (the High preset); SMAA and FXAA stay, FXAA for the Low preset (#81).
- **Jitter**: the projection moves within a pixel at each frame through eight positions of the Halton sequence
  (bases 2 and 3), centered. The view holds the jittered matrices, the previous frame's without jitter, and the
  jitter, so that what is drawn after the anti-aliasing (debug lines) is not moved.
- **Motion in the G-buffer**: each sprite writes how far its pixels moved on the screen since the previous frame,
  from the camera's motion and its own: what it moves over a tick times the ticks since the previous frame (exact
  for steady motion, what a frame shows between two ticks). The orthographic camera makes the quad's motion every
  pixel's, whatever the depth layer. It shares the normal's target, widened from `Rgb10a2Unorm` to `Rgba16Float`
  (normal in red and green, motion in blue and alpha): the 32 bytes a pixel left no room for a fifth target, and
  half floats keep the normal finer than 10 bits did.
- **Resolve before the bloom** (`render.taa`): the lighting draws into the pass's image; each pixel blends a tenth
  of it with nine tenths of its history, read where it stood (the motion of the nearest of its 3 × 3 neighbors, a
  five-sample Catmull-Rom filter), clipped toward the mean into the box its neighbors fill this frame (YCoCg, mean
  plus or minus one standard deviation), colors compressed by their luminance for the blends; into the light
  buffer the bloom and the output read, and into the next history (half floats). The bloom spreads steadied
  highlights. *Amended: the frame's light filtered, a twentieth of it, a wider box
  ([below](#amendment-2026-12-14-issue-228)).*
- **Animated sprites' frame changes rely on the clipping**: a new frame's colors fall outside the box the old one's
  history holds, which is brought to them within a frame. No per-sprite reset was needed.

## Consequences
- The detail inside sprites and the thin highlights hold steady as the camera moves, and edges are smooth, which
  neither SMAA nor FXAA achieved.
- Costs on the reference GPU ([performance.md](../performance.md#temporal-anti-aliasing-94-december-2026)): 0.09 ms
  at 1080p and 0.49 ms at 4K (SMAA: 0.07 to 0.10 ms and 0.31 to 0.35 ms), about 2 ms at 1080p on the GPUs of
  [ADR 0011](0011-hardware-targets.md), to confirm on the hardware; 41 MB at 1080p and 166 MB at 4K for its images
  (SMAA: 21 MB, 83 MB). The Low preset keeps FXAA.
- Paid with every method: the G-buffer's 4 more bytes a pixel (24 instead of 20, 8 MB more at 1080p, a few
  hundredths of a millisecond in the G-buffer pass) and sprites 5 to 15 % slower to prepare (76 bytes each instead
  of 64 for the GPU, a few hundredths of a millisecond at 10,000 sprites).
- The image is a little softer than with SMAA; a negative `MipmapBias` can win sharpness back if a game wants it.
- Whatever changes without motion faster than the history follows (a light switched on, an effect flashing) is
  softened for a few frames, within the clipping's box; a game showing that badly can choose SMAA.
- Debug views of the G-buffer show its jittered layers; the `Motion` view shows the motion.
- Specular anti-aliasing ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)) is less needed: highlights
  no longer flicker with TAA, but still do with SMAA and FXAA.
- Future draws into the G-buffer (static meshes, particles) must write their motion too.

## Amendment (2026-12-14, issue #228)
A new reason: a measurement. The review of 2026-12-14 found that a still picture, steady without anti-aliasing,
pulsed with TAA along contrasted edges (sprites' edges, the floor's joints, the barrels' hoops), some pixels by more
than 16 levels of 255. Each frame brought one texel a pixel, a point sample the jitter moved, at a tenth of the
result: on an edge it fell on one side or the other through the eight positions, and the blend followed.

The share of the pixels whose luma varies by 4 levels of 255 or more over 32 frames captured 7 frames apart, on the
light test with every light and no shadows, 1280 × 720
([how it is measured](../architecture/rendering.md#steadiness)):

| Resolve | Still camera | Camera panning 1 pixel every 7 frames |
|---|---|---|
| No anti-aliasing | 0.00 % | not measured: the review found 0.02 % |
| As decided above | 2.36 % | 6.78 % |
| A twentieth of the frame, alone (the review's trial) | 0.98 % | 5.8 % |
| A box of 1.5 standard deviations, alone (the review's trial) | 1.67 % | 5.1 % |
| The frame's light filtered, alone (the review's trial) | 0.63 % | 3.5 % |
| Sixteen jitter positions, alone (the review's trial) | 3.96 % | 8.0 % |
| **As amended** | **0.22 %** | **2.66 %** |

The resolve becomes:

- **The frame's light filtered**: each pixel takes its 3 × 3 texels weighed by their distance to its center, the
  jitter included (`exp(−2.29 d²)`, the Gaussian nearest a Blackman-Harris window, as Karis), in place of its own
  texel alone. The pass is given the jitter in pixels.
- **A twentieth of the frame** blended with nineteen twentieths of the history, in place of a tenth.
- **A box of 1.25 standard deviations** around the mean, kept within the least and the most of the 3 × 3 texels, in
  place of one standard deviation.
- Eight jitter positions stay: sixteen were measured less steady.

Consequences:

- A still picture holds steady, and a slowly panning one shimmers about 2.5 times less.
- The picture is a little softer again: its mean gradient on the light test falls by 4 % (18 % below no
  anti-aliasing, where it stood 15 % below).
- The history holds about twenty frames instead of ten: what changes without moving (a light switched on, a flash)
  takes twice as long to show in full, and an animation's new frame, or what a moving sprite uncovers, leans on the
  box, wider. The founder judges trails in the test scene and the showcase. Were some seen, the frame's share goes
  back up first: the filter alone brings most of the gain.
- The cost is unchanged within the measurement's noise
  ([performance.md](../performance.md#temporal-anti-aliasings-steadiness-228-december-2026)): the same nine texels
  are read, each weighed by one exponential more.

## Rejected alternatives
- **SMAA by default**, as ADR 0047 had it: cheaper and sharper, but the fine detail and highlights keep shimmering,
  which was most of what the founder saw flicker.
- **A fifth G-buffer target for the motion** (`Rg16Float`): beyond the 32 bytes a pixel every GPU draws into at
  once; the same memory as widening the normal's target.
- **Motion from the depth and the camera alone**, without writing it from the sprites: free in the G-buffer, but
  moving sprites (the walking model) would leave their history behind, trailing or cut by the clipping.
- **TAA after tonemapping**, in ADR 0047's place: the bloom would spread unsteadied highlights, and the history
  would blend colors as displayed rather than as light.
- **A history in the light buffer's format** (`Rg11b10Ufloat`): a tenth of a frame added to a pixel each frame is
  below its precision, so colors would drift and stick; half floats keep it.
