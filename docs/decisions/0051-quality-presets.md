# 0051 — Quality presets: the player's settings in one resource, apart from the scene's look

- **Status**: Accepted
- **Date**: 2026-12-10

## Context
[ADR 0011](0011-hardware-targets.md) asks for presets (Low / Medium / High / Ultra) and per-effect options, Low
holding 60 FPS on GTX 1050 Ti-class GPUs and the Steam Deck. M4's effects each came with their cheaper path, each
in a resource of its own: `LightCulling` (limits, [ADR 0044](0044-tiled-light-culling.md)), `Bloom` (intensity,
reach, resolution and on/off, [ADR 0046](0046-physically-based-bloom.md)), `AntiAliasing` (method,
[ADR 0047](0047-anti-aliasing.md), [ADR 0050](0050-temporal-anti-aliasing.md)). Two kinds of settings were mixed:
what the player chooses for their machine (what an effect costs, or turning it off) and what the game chooses for
its look (how much the bloom glows, how far). Volumes will drive the look per area (exposure, bloom, grading,
[volumes.md](../architecture/volumes.md)); they must never undo what the player chose.

The founder asked that players can make and keep their own profile, not only pick a preset.

The issue also listed the light buffer's precision (`Rg11b10Ufloat` against `Rgba16Float`) as a candidate option.

## Decision
- **One resource for the player's settings, `RenderQuality`**: `anti_aliasing` (`AntiAliasing`),
  `bloom` (`Option<BloomResolution>`, `None` turning it off), `light_culling` (`LightCulling`: the limits, and
  culling on or off to compare). `AntiAliasing` and `LightCulling` are no longer resources; `Bloom` keeps the look
  only, `intensity` and `levels`. The renderer reads `RenderQuality`, its default when the world lacks it.
- **Presets are values, `QualityPreset::quality()`**: a preset is a starting point, not a mode; the player changes
  any field afterwards. `RenderQuality::preset()` recognizes a preset, `None` for a custom profile, shown as
  `Custom` by the profiling overlay. Default: High, the engine's defaults until now (nothing changes for a game
  that sets nothing).

  | | Low | Medium | High | Ultra |
  |---|---|---|---|---|
  | Anti-aliasing | FXAA | SMAA | TAA | TAA |
  | Bloom | Quarter | Half | Half | Half |
  | Point lights / per tile | 1,024 / 64 | 2,048 / 128 | 4,096 / 256 | 8,192 / 512 |

- **Saved as RON**: `RenderQuality` and its fields read and write through serde, missing fields taking their
  default, for a game's settings file. A game keeps the preset's name when `preset()` gives one, so that a player
  on a preset follows it as later versions refine it, and a custom profile whole.
- **Runtime switches** take effect at the next frame: the renderer already made again what an effect needs (the
  anti-aliasing's images, the bloom's levels, the tiles' lists) when its setting changed.
- **No HDR precision option**: the light buffer stays `Rg11b10Ufloat` at every preset. Measured in the test scene at
  night, with the bloom and TAA: switching it to `Rgba16Float` changed the shown image by 0.9 of 255 on average in
  red and green, 1.4 in blue, a little above the dithering's own noise, nowhere a band or a hue shift to see. An
  option that costs memory and bandwidth for nothing visible is left out.

## Consequences
- A game's settings menu edits one resource and saves it; the game's look (and later its volumes) edits others.
- Ultra differs from High only by its light limits for now: the effects to come (shadows, global illumination,
  reflections) each bring their option, from their own milestone, under this resource.
- On the reference GPU every preset costs under 0.5 ms at 1080p and 2.3 ms at 4K in the showcase; Low saves a tenth
  at 1080p, a quarter at 4K, and most of the memory (9 MB of options at 1080p against 46 MB for High), measured in
  [performance.md](../performance.md#quality-presets-81-december-2026). The estimate for GTX 1050 Ti-class GPUs and
  the Steam Deck (about a twentieth of the reference) is well within 60 FPS at every preset, to confirm on the
  hardware.
- The light culling's off switch, a developer's comparison, sits among the player's settings; a settings menu
  simply does not show it.

## Rejected alternatives
- **Presets writing the existing resources**: no change to the API, but the bloom's resource would hold both the
  player's choice and the look, and volumes blending the look would have to leave some of its fields alone; a
  custom profile would be spread over three resources to save.
- **A preset field plus overrides** (`RenderQuality { preset, overrides }`): two ways to say the same settings,
  and every reader resolving them. A plain value with `preset()` recognizing it says the same.
- **A light buffer in half floats for Ultra**: see above, nothing visible; 4 more bytes a pixel for the light
  buffer, the TAA's image of the frame and the bloom's levels.
