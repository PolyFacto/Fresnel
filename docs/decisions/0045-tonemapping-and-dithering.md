# 0045 — Tonemapping: AgX as Blender shows it and ACES filmic, switchable; dithering before the 8-bit surface

- **Status**: Accepted
- **Date**: 2026-12-09

## Context
The light buffer holds the lit image, exposed: 1 is white, a fire or the sun many times that
([ADR 0043](0043-deferred-lighting-and-light-units.md)). Until now the output clipped it: a bright orange fire turned
yellow, then flat white, and its shape was lost. The screen needs a curve that rolls light off toward white
([issue #79](https://github.com/PolyFacto/Fresnel/issues/79)).

The founder models and lights in Blender, whose default view transform since 4.0 is AgX: the game should look like
what the founder saw while modeling. The surface is 8 bits per channel: dark gradients (a torch's falloff on a
smooth floor) band.

## Decision
- **A `Tonemapping` resource**, like `Exposure`: `AgX` or `AcesFilmic`, read each frame. The default is **`AgX`**,
  chosen by the founder in the test scene demo against ACES filmic: the game looks as Blender's viewport. Volumes and post-processing will drive it later.
- **AgX as Blender 4 shows it**, ported from Godot Engine's (MIT license, notice kept in the shader): Rec. 709 to
  Rec. 2020 and AgX's inset in one matrix, a curve with a power sigmoid's toe below middle grey and a Reinhard-like
  shoulder above (Allen Pestaluky's, contrast 1.25, white at 16.29), clipped to white, then the outset back to
  Rec. 709. Measured against Blender 4.5's own color management (OpenColorIO, view `AgX`, display `sRGB`) on
  185 colors from 2⁻¹² to 2⁶ times middle grey in five hues: 1.8/255 apart on average, middle grey exact, at
  most 15/255 in very bright saturated colors (ours slightly lighter). The GPU's output, captured from the screen,
  matches the reference within the same figures.
- **ACES filmic**: Stephen Hill's fit of ACES 1.0's reference rendering and sRGB output transforms, with its
  input and output matrices. Its input is scaled (×1.46) so that it keeps middle grey where AgX does: switching
  between the two compares curves, not brightness.
- **Everything the frame shows goes through the tonemapper**: the picture, the light alone, the emission view, the
  picture in grey under the lights per tile, and the `ClearColor`. The G-buffer's other debug layers are shown as
  they are. The debug lines and the profiling overlay, drawn after, are not tonemapped.
- **Dithering** of the whole image the output pass writes: triangular noise of one 8-bit step at most, added to the
  color's sRGB encoding (the shader encodes, adds, then decodes, since the hardware encodes what it writes), from a
  hash of the pixel (PCG): fixed, so it never flickers. It fades to nothing at black and white, which stay exact.
- **The light buffer stays `Rg11b10Ufloat`**: on a smooth dark gradient, the bands seen without dithering are the
  surface's 8-bit steps, not the light buffer's; dithering removes them. No dithering when lighting writes.

## Consequences
- Bright lights keep their shapes: a fire's core goes white while its edges stay orange. Middle tones show as
  before; what lay between half white and white shows darker, as the curve makes room above it. Scenes tuned
  under the clip may want their exposure raised by about half a step.
- With AgX, a sprite looks in the game as it did in Blender's viewport, under the same lights and exposure.
- `ClearColor` is no longer shown exactly as given: a dark background shifts a little through the curve. Black
  stays black.
- The output pass costs 0.006 ms more at 1280×720 and 0.025 ms more at 3440×1440 on the reference GPU
  ([performance.md](../performance.md#tonemapping-79-december-2026)), a fixed price per pixel: under 0.1 ms
  expected at 1080p on the GPUs of [ADR 0011](0011-hardware-targets.md).
- Flat colors carry a grain of one step: invisible, and what keeps gradients smooth.
- The engine's repository holds code under the MIT license (Godot's AgX): its notice must stay with it.

## Rejected alternatives
- **AgX as Three.js and Filament implement it** (Troy Sobotka's original, a polynomial curve): 5/255 from Blender
  4.5 on average, 43/255 at worst, middle grey 10/255 lighter. Blender 4 changed AgX.
- **Blender's own AgX** (Eary Chow's LUT generator): no license; its LUT is Blender's data. Rebuilding it would
  also mean a 3D texture and its sampling.
- **ACES approximated by Narkowicz's one-line curve**: cheaper by two matrices, but without ACES's change of
  primaries it shifts hues more.
- **The `ClearColor` kept out of the tonemapper** (pixels where nothing was drawn): bloom and translucent effects
  will spread light over the background, which must then go through the same curve.
- **A noise texture or animated noise**: a texture to load for no gain over a hash; noise changing every frame
  reads as film grain, a look for the post-processing volumes to choose.
- **An `Rgba16Float` light buffer**: twice the bandwidth, for bands that do not come from it.
