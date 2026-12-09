# 0042 — G-buffer pass: four 32-bit color targets and a 32-bit float depth, per-pixel depth from the depth layer, opaque sprites batched by material

- **Status**: Accepted
- **Date**: 2026-12-09

## Context
Deferred lighting ([ADR 0005](0005-deferred-pbr.md)) needs the world's sprites to leave, for each pixel of the
frame, what lighting reads: base color, normal, depth, material (ambient occlusion, roughness, metallic) and
emission. Packed sprites carry these five layers ([ADR 0041](0041-gpu-texture-compression.md)), but the engine
loaded only their albedo and blended sprites from the farthest anchor to the nearest
([ADR 0026](0026-sprite-renderer.md), [ADR 0039](0039-animated-sprites.md)): a flat floor tile covered the foot of
a prop standing behind its anchor, a character could not walk through a pillar, and draw calls followed the runs
of a texture along the depth order ([issue #76](https://github.com/PolyFacto/Fresnel/issues/76)).

The G-buffer is written and read again for every pixel of every frame: its size is bandwidth, which the minimum
targets have little of ([ADR 0011](0011-hardware-targets.md)). The WebGPU default limits, which the device asks
for, allow 8 color targets and 32 bytes per pixel across them.

## Decision
- **Four color targets of 4 bytes and a 4-byte depth buffer: 20 bytes per pixel** (41 MB at 1080p). Each keeps
  at least what packed sprites hold:

  | Target | Format | Content | Precision |
  |---|---|---|---|
  | Albedo | `Rgba8UnormSrgb` | Base color; alpha unused | As packed (BC7 sRGB) |
  | Normal | `Rgb10a2Unorm` | World-space normal, octahedral mapping in red and green; blue and alpha unused | Mean 0.08°, max 0.24° (packed: mean 0.33°, max 0.94°) |
  | ORM | `Rgba8Unorm` | Ambient occlusion, roughness, metallic; alpha unused | As packed (BC7) |
  | Emission | `Rg11b10Ufloat` | Emitted light, linear, HDR | 6 and 5 bits of mantissa: about 2 to 3 % of the value, like 8-bit sRGB |
  | Depth | `Depth32Float` | Depth along the view, 0 nearest | 0.12 mm or better over the camera's 2 km of depth |

  The normal precision was measured over two million random directions, quantized as each format stores them.
  The octahedral mapping is the one packed normals use (`shaders/octahedral.wgsl`): one function decodes both.
- **The device requires `RG11B10UFLOAT_RENDERABLE`**, as it requires block compression: every GPU of the
  hardware targets draws into that format (Vulkan on NVIDIA, AMD and the Steam Deck's RADV; DX12 makes it
  mandatory). Without it, the renderer stops at startup with `Error::MissingFeature`.
- **Per-pixel depth**: the sprite's quad faces the camera at its anchor's depth; a packed sprite's fragment shader
  adds the depth layer's offset, `mix(depth_range_m.0, depth_range_m.1, layer)` meters along the view, turned into
  depth buffer units by the view's depth per meter (a new `forward` field of the view uniform, whose `w` holds
  it). The depth test keeps the nearest pixel (`Less`).
- **Alpha test**: a pixel shows where the albedo's coverage, sampled between texels, is at least one half; it is
  discarded elsewhere. The G-buffer holds one surface per pixel: no blending.
- **Plain sprites** (`Sprite`, PNG textures) get a default material in their own fragment shader: the texture as
  base color, the normal facing the camera, flat at their anchor's depth (they write no depth of their own, so
  the GPU can test it early), ambient occlusion 1, roughness 1, metallic 0, no emission.
- **Batches by material, no depth order**: a sprite's draw key is its material (plain texture or packed page,
  plain ones first, so that the pipeline changes once), then its entity's index, so that which of two sprites at
  the same depth shows never changes between frames. Draw calls become one per texture or page.
- **Packed pages bind their five layers in one bind group** (`gpu_pages.rs`). The sheets load every layer of each
  page as textures (`SpriteSheets::pages`); a page draws once all five are on the GPU, and binds them again when
  any is copied again (hot reload). A page with a layer that failed to load shows the checkerboard.
- **A temporary output pass** makes the image from the G-buffer until lighting
  ([issue #77](https://github.com/PolyFacto/Fresnel/issues/77)): the albedo, unlit, with `ClearColor` where the
  depth was not written. It reads the targets with `textureLoad`, one triangle covering the screen. The debug
  lines are drawn over it in the same pass, the profiling overlay after it.
- **A debug view** (`dev` feature): F4 in the windowed runner shows each layer in turn (albedo, normals, depth,
  roughness, metallic, ambient occlusion, emission), the output pass choosing what it reads.

## Consequences
- A character walks through a pillar and is cut by it pixel by pixel; props stand on a floor whatever their
  anchor; a game needs no sorting trick.
- Draw calls: the sprite demo goes from 19 to 5, the test scene from 17 to 8, the sprite stress demo from 6 or 7
  to 4 ([performance.md](../performance.md#g-buffer-76-december-2026)).
- The GPU pays a fixed cost per pixel, whatever is drawn: 0.03 ms at 1280×720 and 0.11 ms at 3440×1440 on the
  reference machine, where the blended pass took 0.01 and 0.03 ms. The minimum targets have about a fifth of its
  bandwidth: under 0.5 ms expected at 1080p, to measure on the hardware.
- Packed sprites write their depth: the GPU cannot reject their hidden pixels before shading them. Overdraw of
  packed sprites costs their whole fragment shader (five samples).
- Soft edges of PNG sprites become hard; translucent sprites wait for the forward pass (ADR 0005). Edges are to be
  smoothed after lighting (anti-aliasing, a later milestone).
- The G-buffer is made again at each window size: a resize allocates 20 bytes per pixel anew.
- Blue and alpha of the normal target (10 and 2 bits) and the alpha of the albedo and ORM targets are free for
  later needs (a material identifier, flags) without a new target.
- The profiling overlay keeps the sprite shader's blended path (`fragment_blended`): one shader for every quad.

## Rejected alternatives
- **Emission in `Rgba16Float`**: no GPU feature needed, but 8 bytes per pixel instead of 4, for a precision 8-bit
  emission layers do not have.
- **Emission written straight into the light buffer**: saves a target, but the light buffer (HDR, #77, #79) does
  not exist yet, and it would tie the G-buffer to how lighting accumulates.
- **Normals as X, Y and Z in `Rgb10a2Unorm`**: finer (max 0.1°), but takes the blue channel, and an encoding of its
  own next to the octahedral one packed sprites need anyway.
- **Normals in `Rg16Float`**: the same 4 bytes, finer than any sprite needs, with no channel to spare.
- **`Depth24Plus`**: the same memory, but its format is the driver's choice, which later passes reading depth
  would have to allow for.
- **Keeping the depth order for opaque sprites**: the depth test makes it useless, and it splits batches.
- **One pipeline for plain and packed sprites**, with 1 × 1 default textures for missing layers: the normal facing
  the camera depends on the camera, which no texture holds, and plain sprites would sample five textures for one.
- **Separate render pass for the debug lines**: one more pass for a few segments; lighting (#77) will decide where
  they go.
