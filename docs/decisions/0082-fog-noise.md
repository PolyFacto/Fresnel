# 0082 — Fog noise: still Perlin noise from a small tiling texture, swirls resized by fading octaves

- **Status**: Accepted
- **Date**: 2026-12-14

## Context

[Issue #220](https://github.com/PolyFacto/Fresnel/issues/220), M8. The height fog of #197 and the volumetric fog of
#198 lay an even mist, exponential in height only: a pit's mist reads as a tinted layer, not as fog. The issue breaks
it up with noise, on its height and on its density, and leaves two choices to this record: how the noise is made (in
the shader or read from a texture, "decided by measure"), and how the size of its swirls blends across a volume's
margin without stretching them.

What constrains it:

- **Both kinds of fog read one density field** ([ADR 0080](0080-volumes-and-post-processing.md#fog),
  `shaders/fog_density.wgsl`): the closed form in the lighting pass at Low, the grid of cells from Medium up. The
  noise must be the same in both.
- **Every field of `Fog` is optional and blended by place**, each volume naming what it changes.
- **The Low preset holds 60 FPS on GTX 1050 Ti-class GPUs** ([ADR 0011](0011-hardware-targets.md)), about a twentieth
  of the measuring machine's: what the lighting pays per pixel at Low counts twenty times there.
- **No new crate, no asset** (the issue).
- **The temporal anti-aliasing and the grid's reprojection** blend frames: the noise must be smooth.
- **When starting the issue, the founder chose a still mist**: no wind, no drift, no animation.

## Decision

### Three new fields on `Fog`

`height_variation_m` (how far the mist's height rises and sinks), `density_variation` (how much its density grows and
thins, as a share of it) and `swirl_size_m` (the size of the largest patches). They are optional and blended like the
others. The defaults are 0, 0 and 2 m: an even mist.

- **The height** is moved by a noise over the ground (`x`, `y`): `height_m + height_variation_m × n`. The closed form
  reads the height where the surface lies, as before, so the surface of the mist rolls at every preset.
- **The density** is moved by a noise in 3D: `density × max(1 + density_variation × n, 0)`. The cells of the
  volumetric fog sample it, so it billows in the air, lit by the lights. The closed form reads it where the surface
  lies: at Low, the mist shows patches on the ground, not billows.
- **The two noises use apart places of the same lattice**, so the one does not follow the other.

### The noise: Perlin's, as Blender's, read from a texture

- **Perlin's improved gradient noise in 3D**, the noise of Blender's *Noise Texture*, so that the light test
  compares like with like.
- **Three octaves**: the swirls, then swirls half and a quarter as large, each half as strong (Blender's *Detail* 2,
  *Roughness* 0.5, *Lacunarity* 2). The sum is normalized as Blender normalizes it, then multiplied by a contrast of
  2.5 and kept within −1 and 1. Blender's normalized noise deviates by about 0.18; after the contrast it deviates by
  about 0.45, and about one point in a hundred reaches −1, so a variation of 1 leaves clear patches.
- **Made once, on the CPU at startup, into a 64³ texture** (`fog_noise.rs`). The texture holds 8 cells of the lattice
  along each axis, 8 texels a cell, one signed byte a texel: 256 KB. It takes 10 ms in a release build. A sampler
  repeats it across space, and each octave is one filtered lookup.
- **Each octave is turned about the vertical by the golden angle and shifted** by a fixed amount for each power of
  two. The octaves, each repeating every 8 of its cells, then never repeat together.
- **Still**: nothing moves with time.

**Measured** (showcase, `--fog` with noise, 1080p): computed in the shader, the noise cost the lighting pass
0.27 ms more at Low, which then took four times as long as with an even mist. From the texture, it costs 0.03 ms
([performance.md](../performance.md#fog-noise-220-december-2026)). The grid's cells pay more for the texture than for
the computation (0.15 ms against 0.06 at High), but the lighting pays for each pixel at every preset, the grid only
from Medium up. One noise must serve both, so the texture wins.

### The swirls' size, never stretched

A noise read at `point / swirl_size_m` stretches wherever the size changes, across a margin. Here, **the octaves are
only ever read at sizes that are whole powers of two** (`2^m` meters, the same lookup for the same `m` everywhere).
The swirls' size selects which octaves are read and how strongly:

- `level = log2(swirl_size_m)`, `whole = floor(level)`, `between = level − whole`.
- Four octaves are read, at `2^(whole+1)`, `2^whole`, `2^(whole−1)` and `2^(whole−2)` meters, of strengths
  `0.5^(between−1)`, `0.5^between`, `0.5^(between+1)` and `0.5^(between+2)`. The largest is faded in by `between`,
  the smallest faded out by `1 − between`.
- At a whole power of two this is exactly Blender's three octaves. As the size grows towards the next power, the next
  larger octave fades in and the smallest fades out. The noise changes continuously with the size and is never
  stretched.
- **The sum is normalized by the root of its strengths' squares**, so that it varies as much at any size. A sum
  normalized as Blender's would lose 12 % of its contrast halfway between two powers.

The field itself is blended in meters, as every other: the octaves take care of the rest. A test measures the noise's
roughness at sizes between 1 and 4 m: it changes by under 10 % once scaled by the size (it would change by up to 2
times if stretched), and its deviation by under 25 %.

### Elsewhere

- **Scenes** write the new fields only when named; **scripts** read and write them as `Fog`'s others; **the editor**
  shows them in the fog's inspector (the density's variation as a slider from 0 to 1, the swirls no smaller than
  25 cm, for swirls smaller than a few of the grid's cells would shimmer as the camera moves).
- **The light test** breaks up its floor's mist (height ± 15 cm, density ± 80 %, swirls of 1 m).
  `light_reference.py` builds the same octaves from Blender's *Noise Texture* nodes, one a size, weighed the same
  way: the same swirls' size and contrast, another pattern.

## Consequences

- A pit's mist rolls and breaks into patches at every preset, in billows from Medium up. A volume without noise stays
  even, as before, and pays nothing more than one branch.
- 256 KB of GPU memory and 10 ms at startup, whether a scene has fog or not. Two more bindings in the lighting pass and
  in the volumetric fog.
- The noise repeats nowhere a player would see, but it does repeat along the vertical every 8 swirls. Mist lies in
  layers thinner than that.
- At Low, density patches lie on the ground: a limit of the closed form, written in
  [rendering.md](../architecture/rendering.md#height-fog).
- A mist that drifts would need a time offset and a rule for wind blended across margins (the offset's difference
  grows with time). A later issue would decide it, if a game asks.

## Rejected alternatives

- **The noise computed in the shader** (hashing the lattice's corners per octave): no texture and no repetition, but
  four times the lighting's fog cost at Low, measured.
- **One texture holding the three octaves already summed**: one lookup instead of four, but the swirls' size could
  then only be read by scaling the coordinates, which stretches the swirls across a margin.
- **The swirls' size blended in log space, or one noise per volume blended afterwards**: the first still stretches
  them; the second costs a noise per volume in view, for every pixel.
- **Wind and drift**: the founder's choice when starting the issue.
