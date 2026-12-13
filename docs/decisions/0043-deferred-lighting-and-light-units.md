# 0043 — Deferred lighting: physical light units, lights as components, a pre-exposed 32-bit light buffer

- **Status**: Accepted; every point light at every pixel, 64 at most, is superseded by
  [0044](0044-tiled-light-culling.md): each pixel reads the lights its tile lists, thousands at most; the temporary
  clip by [0045](0045-tonemapping-and-dithering.md): the output tonemaps and dithers; the `Exposure` games set by
  [0080](0080-volumes-and-post-processing.md): volumes set it, automatic exposure waiting for a game that needs it
- **Date**: 2026-12-09

## Context
The G-buffer ([ADR 0042](0042-gbuffer-pass.md)) holds, for each pixel, what lighting reads; the frame showed its
albedo, unlit. Deferred PBR ([ADR 0005](0005-deferred-pbr.md)) must now light it: materials react to every light
without touching the sprites ([issue #77](https://github.com/PolyFacto/Fresnel/issues/77)). This fixes how lights
are described (units, where they live, scene files), the lighting model, and the image lighting writes, which
tiled culling (#78), tonemapping (#79), bloom (#80) and the forward pass will build on.

The target games are dark: torch-lit halls at night, spells, embers, as well as days outside. A light's brightness
must mean the same in every scene, and a scene must be adjustable as a whole.

## Decision
- **Physical units.** A `PointLight` gives a luminous power in **lumens** (`intensity_lm`: 800 for a 60 W bulb), a
  `DirectionalLight` an illuminance in **lux** (`illuminance_lux`: 100,000 for the noon sun, 0.3 for a full
  moon), an `AmbientLight` the illuminance in lux of a surface facing up under its sky. Colors are apart from
  brightness. Surfaces send luminance (candelas per square meter) to the camera.
- **The camera's exposure comes with them** (`Exposure`, a resource: EV100, as photographers count it,
  `1 / (1.2 × 2^EV100)` turning luminance into the value shown). Physical units cannot be shown without it: a torch
  and the sun differ by a factor of 10,000. It was scoped in #79; that issue keeps tonemapping and dithering.
- **Lights are components**, not resources: `PointLight` at its entity's interpolated `Position`;
  `DirectionalLight` (heading and elevation, like the camera) and `AmbientLight` (sky and ground colors) on any
  entity. Scene files hold only entities, so a scene carries its sun and its ambience with no change of format, and
  the editor will select them like anything else. The renderer uses one directional and one ambient light: that of
  the entity of the smallest index, with a warning if there are several. Without any ambient light, a default one,
  white, as bright as shows matte base colors as they are at the default exposure: a world without lights looks as
  before.
- **Emission's brightness is per sprite.** Blender's renders give emission's color, clamped to 1
  ([asset-pipeline.md](../asset-pipeline.md#rendering-sprites-from-blender)); `AnimatedSprite::emission_nits` (and
  `emission_nits` in scene files) gives the luminance of the layer's white, 100 cd/m² by default: a glow that reads
  well at the exposures of torch-lit scenes. The G-buffer's emission holds candelas per square meter.
- **Lighting model**: metallic and roughness. Specular: GGX distribution, height-correlated Smith visibility,
  Schlick's Fresnel, 4 % reflectance for non-metals, roughness at least 0.045. Diffuse: Lambert, the base color of
  non-metals. Point lights fall off with the inverse square of the distance, faded smoothly to nothing at their
  `range_m` (`(1 − (d/r)⁴)²`, Karis 2013), and never closer than 1 cm.
- **Ambient light**: a hemisphere, the sky's above and the ground's below, blended by the normal for the diffuse
  part; and reflected, so that metals never go black: the hemisphere seen along the reflected direction (its
  horizon sharp on polished surfaces, blurred on rough ones), weighted by Karis's fit of the environment's
  reflection over GGX (2014). Both are multiplied by the ambient occlusion.
- **A lighting pass** after the G-buffer's: one triangle covering the screen; each pixel's position rebuilt from its
  depth through the inverse view-projection (a new field of the view uniform), its normal unfolded from the
  octahedral mapping; ambient, directional, then every point light, plus emission.
- **The light buffer is `Rg11b10Ufloat`, pre-exposed**: the lighting pass multiplies by the exposure before
  writing, so that values stay near those shown, where 6 and 5 bits of mantissa keep 2 to 3 % of each value. 4
  bytes per pixel; the device already requires drawing into the format (ADR 0042).
- **Every point light at every pixel, at most 64** (superseded by [ADR 0044](0044-tiled-light-culling.md)), in a
  read-only storage buffer, until tiled culling (#78):
  beyond, the first ones found are kept, with a warning. The limit bounds the worst case: 64 lights reaching every
  pixel cost 0.5 ms at 3440×1440 on the reference GPU.
- **A temporary clip** of the light buffer to what the screen shows, in the output pass, until tonemapping (#79).
  `ClearColor` is written as it is where nothing was drawn: not lit, not exposed.
- **Debug and profiling**: the debug view shows the light alone (white base colors, no emission) after the picture;
  the emission view shows emission under the exposure. A GPU zone `render.lighting`, a counter `render.lights`.

## Consequences
- A light's brightness means the same everywhere: a torch is lost in daylight and rules the night, and one exposure
  per scene sets how it looks. Games set an exposure for each mood; automatic exposure comes with volumes.
- Glowing sprites must be told how bright they are, by the game: the default suits the dark. In daylight, a
  fire needs thousands of cd/m² to show (the test scene's braziers look dark by day).
- Until shadows (M5), every light passes through walls and roofs: the sun lights the inside of a house; inside
  scenes are lit by ambient and point lights.
- The GPU pays the lighting pass for every pixel: 0.011 ms at 1280×720 and 0.046 ms at 3440×1440 with no point
  light, plus about 1.4 µs per megapixel for each point light reaching the pixel, and two thirds of that for each
  that does not, on the reference GPU ([performance.md](../performance.md#deferred-lighting-77-december-2026)).
  The minimum targets have about a twentieth of its compute power: a few dozen lights at 1080p, until culling.
- The light buffer adds 4 bytes per pixel to the G-buffer's 20, made again at each window size.
- Sprites carry their emission's brightness (a 32-bit float) in the same 64 bytes: their tint goes to the GPU in
  16 bits per component, from 0 to 1. A tint above 1 no longer brightens a sprite, which lighting makes
  meaningless anyway (a surface sending back more light than it receives). At 68 bytes, an instance straddled
  cache lines and the sprites' preparation took 2 to 15 % longer.
- Tonemapping (#79) reads the light buffer instead of the clip; bloom (#80) and the forward pass draw into or from
  it.

## Rejected alternatives
- **Engine units with no physical meaning** (intensity 1 = "bright"): nothing to calibrate against, and every
  scene's lights to retune when another is added. Blender's watts were considered too: Cycles gives them no fixed
  photometric meaning.
- **Directional and ambient lights as resources**: scene files would need a new section for resources, and two
  scenes spawned together would fight over them.
- **Leaving the exposure to #79**: the demo could not show a sun and a torch at once.
- **Emission's brightness in the packed sprite's description, from Blender's emission strength**: needs the
  render script and the packer to change, and Blender's strength has no photometric meaning either. The component
  can still take a default from the description later.
- **Emission shown at a fixed brightness whatever the exposure**: fires would look the same at noon and at night.
- **`Rgba16Float` light buffer**: finer and with an alpha, at 8 bytes per pixel instead of 4, written and read by
  every later pass. To revisit if banding shows in dark gradients after dithering (#79).
- **Exposure applied after lighting, in the output**: values in lux-lit candelas reach tens of thousands, where
  11-bit floats lose detail in the darks of the same image.
- **Lights in a uniform array**: tiled culling will need thousands, in storage buffers anyway.
