# 0047 — Anti-aliasing: SMAA 1x after tonemapping, FXAA for the Low preset

- **Status**: Accepted; the default (SMAA) superseded by [0050](0050-temporal-anti-aliasing.md), TAA by default;
  the `AntiAliasing` resource by [0051](0051-quality-presets.md), a field of `RenderQuality`
- **Date**: 2026-12-10

## Context
A sprite shows on a pixel where its image covers more than half of it ([ADR 0042](0042-gbuffer-pass.md)): its
edges are hard and stair-stepped, and they crawl as the camera moves. Highlights thinner than a pixel on polished
metal flicker too, which is why the bloom holds them back ([ADR 0046](0046-physically-based-bloom.md))
([issue #91](https://github.com/PolyFacto/Fresnel/issues/91)).

Constraints: a deferred G-buffer cannot blend a sprite's edge with what lies behind it (normals, depth and
materials would be averaged across objects), so MSAA would mean a G-buffer four times larger and lighting per
sample; the founder is wary of TAA (its blur and trails on animation); the quality presets (#81) need a cheaper
path for the Low tier ([ADR 0011](0011-hardware-targets.md)).

The methods were compared in the test scene demo, still and with the camera drifting, the founder choosing by eye.

## Decision
- **Edge anti-aliasing after tonemapping**, on the image the screen shows (`render.anti_aliasing`): the output
  writes the frame's image sRGB-encoded into an image of its own, 10 bits a channel (`Rgb10a2Unorm`), so that
  contrasts follow what the eye sees and the dithering after the smoothing still breaks bands
  ([ADR 0045](0045-tonemapping-and-dithering.md)); the last pass dithers into the surface. The debug lines are
  drawn after it.
- **SMAA 1x by default** (Jimenez et al., 2012, High preset): ported to WGSL from the reference implementation
  (MIT), its precomputed area and search textures embedded. Silhouettes are smoothed and the inside of sprites stays
  sharp; about 0.08 ms at 1080p and 0.3 ms at 4K on the reference GPU.
- **FXAA for the Low preset** (Lottes, 2009, its quality algorithm, own implementation): about 60 % of SMAA's cost
  at 1080p, a little softer inside sprites.
- **An `AntiAliasing` resource**: `Smaa` (default), `Fxaa` or `Off`. Off, no pass runs and no image is made. The
  profiling overlay shows the one in use.
- **No specular anti-aliasing for now**, and **the camera keeps moving smoothly**
  ([ADR 0030](0030-smooth-camera-motion.md) stands): both were tried and turned down (below). The founder does not
  want the camera snapped to pixels; specular anti-aliasing will be tried again from mipmapped normals
  ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)).
- **The test content is rendered at 128 pixels per meter**: at 64, sprites were stretched 1.5 times at 1080p, the
  image soft and the brazier's legs a pixel wide, breaking up as the camera moved; at 128 they are drawn a little
  smaller than rendered (about 1.3 texels per pixel), sharp.

## Consequences
- Sprites' silhouettes are smooth, still and moving, for a fixed price whatever the scene: about 1.5 ms at 1080p
  on the GPUs of [ADR 0011](0011-hardware-targets.md) with SMAA, 0.9 ms with FXAA, to confirm on the hardware
  ([performance.md](../performance.md#anti-aliasing-91-december-2026)).
- **What remains**: as the camera moves, detail a texel wide inside sprites (a pillar's flutes, a barrel's staves,
  the floor's joints) shimmers. Comparing frames of the drifting camera showed that it is most of what flickers,
  not the silhouettes, and edge anti-aliasing never sees it. This corrects [ADR 0030](0030-smooth-camera-motion.md),
  which expected a slight softening only: lit through their normals and sharper, the sprites shimmer. Mipmaps
  answer it, as engines drawing high-definition sprites do ([issue #92](https://github.com/PolyFacto/Fresnel/issues/92)).
- Highlights thinner than a pixel still flicker unless the bloom holds them back: the bloom keeps its per-texel
  weighting ([ADR 0046](0046-physically-based-bloom.md)).
- Games pick the method per quality preset; post-processing volumes have nothing to set here.

## Rejected alternatives
- **TAA, for now**: smooths both edges and fine detail, but blurs and may leave trails on moving and animated
  sprites. Left out of this choice; the founder will judge it in the demo after the mipmaps, wary of trails
  ([issue #94](https://github.com/PolyFacto/Fresnel/issues/94)).
- **MSAA**: a G-buffer several times larger, lit per sample where samples differ, and sprites' edges come from
  their image's alpha, not from geometry: MSAA would need alpha-to-coverage too. Far beyond the Low tier.
- **Specular anti-aliasing** (Tokuyoshi and Kaplanyan, "Stable Geometric Specular Antialiasing with
  Projected-Space NDF Filtering", 2021: GGX's roughness widened by how much the normal varies within a pixel, in
  the G-buffer pass): free to run, it turned a one-pixel highlight on the polished ball into a steady spot, but the
  normals' variation, measured between neighboring pixels, changes itself as the camera moves a fraction of a pixel;
  the founder saw the scene shimmer more with it. On a very polished surface under a close light, the widened lobe
  also showed a broad bright wedge. To try again once normals have mipmaps, whose averaged length measures their
  variation steadily ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)).
- **Edge anti-aliasing from coverage**: each sprite recorded in the G-buffer's spare alphas where its edge passes
  within the pixel, from its image's coverage, and a pass blended each pixel the edge cuts with its neighbor
  across it. Packed sprites' coverage is 0 or 1 per texel, so the edges it rebuilt kept the texels' stairs, and it
  smoothed less than SMAA, still or moving, for 0.05 ms at 1080p and a costlier G-buffer pass.
- **Snapping the camera to whole pixels** (tried again, since the shimmer is new since ADR 0030): still sprites
  were drawn the same at every frame (1,152 pixels changing visibly between two frames of the drifting camera, 4
  snapped), but slow pans stepped, which the founder rejected again. Snapping to the sprites' texels in an image
  of their density, resampled to the screen with the remaining fraction (what pixel-art engines do), would keep
  motion smooth, at the cost of rendering at the sprites' density instead of the screen's; mipmaps were preferred,
  the usual answer for high-definition sprites. The founder does not want the camera snapped to pixels in any form.
- **FXAA by default**: half SMAA's cost, but it softens the inside of sprites, which SMAA keeps sharp.
