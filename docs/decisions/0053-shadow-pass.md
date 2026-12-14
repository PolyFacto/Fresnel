# 0053 — Shadows in a pass of their own: half resolution, smoothed in time and space, a few lights at once

- **Status**: Accepted; a sixth pass, for casters hidden behind nearer sprites, added by
  [ADR 0054](0054-shadows-of-hidden-casters.md); the four channels for the whole screen and their fades superseded by
  [ADR 0083](0083-shadows-by-place.md); half resolution's shimmer beside silhouettes measured and accepted on
  2026-12-14 ([Amendment](#amendment-2026-12-14-issue-229))
- **Date**: 2026-12-10

## Context
The prototype of [ADR 0052](0052-screen-space-shadows.md) found the shadows inside the lighting pass, for every
pixel of the screen and every light casting shadows. It was not shippable
([issue #83](https://github.com/PolyFacto/Fresnel/issues/83)):

- grainy shadow edges, from the noise moving the steps, which the temporal anti-aliasing's clipping only partly
  averaged (and not at all under FXAA or SMAA);
- thin casters (a walking character's legs) flickering, falling between two steps;
- 0.6 ms at 1080p and 4.4 ms at 4K on the reference GPU for 24 steps, about 12 ms at 1080p on the minimum tier
  ([ADR 0011](0011-hardware-targets.md)), where the Low preset aims for about 2 ms;
- a cost growing with every point light casting shadows, without a bound;
- the cost options (`is_enabled`, `steps`) in `Shadows`, the scene's look, instead of the player's settings
  ([ADR 0051](0051-quality-presets.md)).

## Decision
- **A pass of its own, between the G-buffer and the lighting**, of five steps, drawn at the **shadows'
  resolution** (half the screen's by default):
  1. **depth**: for each pixel of the shadows, the front and the back of what its screen pixels show, in one
     `Rg32Float` texture the march reads once per step (where the prototype read two textures), and the normal and
     the motion of the nearest;
  2. **march**: as in ADR 0052, the steps moved by an **interleaved gradient noise** of the pixel and the frame
     (64 frames before it repeats). Towards the directional light they are **crowded near the pixel** (the `n`-th
     of `N` at `(n/N)²` of the way), where contact shadows need them; towards a point light, **crowded at both
     ends** (a smoothstep of `n/N`): what holds a light (a brazier's bowl) stands near it and shadows a wide cone,
     which sparse steps there found only in turns, leaving the brazier's shadow mottled and half its size;
  3. **temporal**: blended with its **own history** (a twentieth of the frame), found through the motion, each of the
     four bilinear taps kept only where its depth agrees (within 15 cm); **the history is clamped to the least and
     the most visibility of the 5 × 5 pixels around this frame**, not to their mean and spread as the temporal
     anti-aliasing does: a walking character's shadow leaves no trail, and at a shadow's edge, where the noise
     spans both, it stays whole. Over 3 × 3 pixels, where few steps find a caster (a soft edge), the neighborhood
     often missed it wholly and the history followed the noise: mottled shadows;
  4. and 5. **blur**: separable, binomial (radius 3), stopping where the depth jumps (30 cm) or the normal turns.
  Measured on the soft edge of a brazier's shadow at Low (8 steps, FXAA, still camera), the change from frame to
  frame: halved from a tenth of the frame and a radius of 2 (most of it from the history); a golden-ratio
  sequence per pixel instead of the noise moving across the screen changed nothing; the history unclamped,
  little.
- **Brought to the screen where it is read**: the lighting, and the output's shadows debug view, blend the four
  nearest pixels of the shadows, weighed by how near they stand and by how near their depth is to the pixel's
  (`shaders/shadow_mask.wgsl`). A pass bringing them to the screen's resolution first was measured: its writes and
  reads of a screen-sized image cost more (0.042 ms at 1080p) than the lighting's four reads (0.015 ms). Normals
  are not weighed there: the blur weighed them already, and reading them at every screen pixel cost a quarter more.
- **The front and the back of a pixel of the shadows are conservative**: the front is the nearest of its screen
  pixels; the back, the nearest's, extended by those of the others whose interval overlaps it, never the farthest
  back of all: that one would join a character's leg to the floor behind it into a wall.
- **A surface facing away from a light is in its own shadow** (visibility 0, without marching). The lighting
  lights none of it anyway, but the floor next to it reads it where a pixel of the shadows covers both: counted
  lit, a prop standing in shadow showed a lit rim at its foot.
- **Four channels, one pool of slots for the sun and the point lights**: each light casting shadows takes one of
  the four channels of the shadows' images. They are given each frame by how much light each brings where the
  camera looks: the directional light by its illuminance, a point light by its intensity over the square of its
  distance to the camera's target (at least 1 m). **The directional light competes like the others**: a faint
  moon in a cave leaves its slot to the torches near the camera. A light keeps its channel until another brings
  **twice** as much (so that flickering fires or a light passing do not swap them each frame), and a channel's
  history starts again when another light takes it. Lights without a channel light without shadows.
- **A light giving its channel up while still in view fades its shadows out, and the next fades them in**
  (0.25 s each, `strengths` in the settings, which the passes reading the shadows apply): a light taking a
  channel no longer makes another's shadows pop out, and its own first frames, noisy while its history fills,
  show faintly. A light gone (out of view, despawned) gives its channel at once. Lights that pass quickly near
  the camera (a fired projectile) would take the fires' channels for their short flight: games give shadows to
  the lights that hold the scene (the showcase's orbs cast none).
- **The cost options move into `RenderQuality`**: `shadows: Option<ShadowQuality>`, with `resolution` (`Half`,
  `Full`), `steps` and `max_lights` (at most 4); `None` turns them off. `Shadows` keeps the look:
  `thickness_m`, `sun_reach_m`.

  | | Low | Medium | High | Ultra |
  |---|---|---|---|---|
  | `resolution` | `Half` | `Half` | `Half` | `Full` |
  | `steps` | 8 | 12 | 16 | 24 |
  | `max_lights` | 2 | 3 | 4 | 4 |

- **A `Shadows` debug view**: the picture in grey, each channel's shadows tinted with its color, and a circle of
  that color around each point light holding a channel.
- **Refused: penumbrae** (shadows softening away from their caster): the blur already softens the edges; to add
  when a game needs them.

## Consequences
- No grain, no flicker of thin casters, no trail behind a moving shadow under every anti-aliasing method, the
  history giving about twenty frames of steps for one; lights changing channels fade their shadows over half a
  second instead of popping.
- On the reference GPU, 0.14 to 0.17 ms at 1080p and 0.7 to 1 ms at 4K at Low to High, Ultra (full resolution)
  0.8 ms and 3.6 to 4.8 ms ([performance.md](../performance.md#shadow-pass-83-december-2026)). Low on the
  minimum tier: around 3 ms at 1080p by estimate, above the 2 ms aimed at: the depth, temporal and blur steps, which do not
  depend on the steps or the lights, are two thirds of it. To confirm on the hardware
  ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).
- GPU memory: 52 bytes per pixel of the shadows (the front and back and the history twice, for this frame and the
  previous one): 27 MB at 1080p at half resolution, 108 MB at 4K; four times as much at full resolution.
- At most four lights cast shadows at once, the brightest where the camera looks; a scene with more must accept
  that the faintest light without them. Games choose which lights may cast them (`with_shadows`), the presets how
  many do.
- Half resolution softens the shadows of details thinner than two pixels.
- **Still what the camera does not see casts nothing** (ADR 0052): a pillar hidden behind a character passing in
  front of it casts no shadow while it is hidden, which shows often in isometric scenes.
  [Issue #108](https://github.com/PolyFacto/Fresnel/issues/108) is to keep a second layer of depth for it.
- Supersedes ADR 0052's placement of the shadows in the lighting pass, its `Shadows::is_enabled` and
  `Shadows::steps`, and "the directional light always casts shadows".

## Amendment (2026-12-14, issue #229)
A new reason: a measurement. The review of 2026-12-14 found pixels varying along silhouettes with shadows on and
the camera panning: 1.0 % of them by 4 levels of 255 or more without anti-aliasing, 0.01 % without shadows
([performance.md](../performance.md#shadows-steadiness-229-december-2026)). The history was suspected; it is the
half resolution. A pixel of the shadows finds them at one point, with one normal, for 2 × 2 pixels of the screen;
as the camera moves a pixel, the grid falls on other pixels of the picture and those beside a silhouette or a
crease read another answer. They flip between two values with the grid's position, without noise; at full
resolution (Ultra) 0.07 % vary, and with a still camera none at any preset.

- **High stays at half resolution.** At full resolution its shadows cost four times as much (0.36 → 1.42 ms at
  1080p, 1.30 → 4.98 ms at 4K on the reference GPU, the bench's whole GPU frame doubling), and under the temporal
  anti-aliasing High comes with, the gain is within the resolve's own shimmer while panning (2.04 % → 1.78 %,
  2.66 % without shadows).
- **Refused: weighing the shadows' pixels by their normals when bringing them to the screen**, which this
  decision left out for its cost: measured, it makes the shimmer worse (0.97 % → 1.24 % at Medium), a pixel of
  the screen reading its shadows farther from where it stands.
- **Accepted as a limit of half resolution**, at Low and Medium and wherever the player turns the temporal
  anti-aliasing off: a thin line beside silhouettes shimmers while the camera moves. Moving the grid from frame to
  frame, for the history to average its positions, would remove it at the price of softer shadows and of every
  pass of the shadows following the grid: [issue #239](https://github.com/PolyFacto/Fresnel/issues/239),
  if it shows in a game.
