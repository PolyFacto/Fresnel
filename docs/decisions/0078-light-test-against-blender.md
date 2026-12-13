# 0078 — The light test: Fresnel's lights checked against Cycles, 683 lumens per watt, frames captured by the renderer

- **Status**: Accepted
- **Date**: 2026-12-13

## Context

[Issue #180](https://github.com/PolyFacto/Fresnel/issues/180), the first of M8: each light of the engine must read as
in Blender. The founder judges the art in Blender, where the sprites come from; a light that is brighter, softer or
redder in the game than in Blender is a surprise each time a scene is lit. Until now nothing compared them: the
light units of [ADR 0043](0043-deferred-lighting-and-light-units.md) are physical, but Blender counts lights in
watts and its world in its own strength, and the exposure and the tonemapper had been matched to Blender only for
colors already lit ([ADR 0045](0045-tonemapping-and-dithering.md)).

The comparison must be repeatable: #182 (spot and area lights), #183 (their shadows) and #190 (all of M8 in the
editor) reuse the scene, and so will the reflections (M9). It must also be measured: two pictures side by side hide
a 10 % difference.

## Decision

- **A scene and a demo**: `examples/light_test` shows the test scene's props and a plaster wall (a new prop of
  `test-scene`, matte grey, for falloff and shadows) on a 20 × 20 m floor, with an ambient light, three suns (low
  sun, noon, moon), three point lights (near the wall, high and bright, short-ranged) and the brazier's and test
  model's emission. Keys show each light alone or all together, step through the suns, change exposure,
  tonemapper, quality preset and bloom (off by default). The exposure meters the light reaching the camera's
  target, so that every light alone shows in the middle tones.
- **Frames captured by the renderer** (`Renderer::capture_next_frame`, `take_captured_frame`, development builds):
  the next frame presented is copied into a buffer and read back without waiting, as picking does (they share
  `ImageLayout`); `Texture::encode_png` writes it. The surface is made copyable in development builds, when the
  backend allows. A demo keeps nothing in sight but the picture: the capture waits for the scene to settle, the
  legend is cleared, time stands still.
- **Each capture describes itself** (`shot.json`): camera, exposure, tonemapper, every light on and every sprite in
  the world's units. `fresnel_tools light-reference <captures> --models <directory>` builds the same scene in
  Blender from it (`blender/light_reference.py`: the models' own Blender files, the same orthographic camera, the
  same exposure and AgX) and renders it with Cycles, **direct light only** (no bounce), then writes for each capture
  Fresnel | Blender | difference and the numbers of the difference (`comparison.txt`).
- **683 lumens per watt.** Cycles' lights are radiometric (watts, W/m²); Fresnel's photometric. The conversion is
  the luminous efficacy of 555 nm light, the definition of the candela, with Blender's white as that light:
  - a point light of *P* lm is a Cycles point of *P* / 683 W, radius 0, its soft falloff off;
  - a sun of *E* lux is a Cycles sun of strength *E* / 683;
  - an ambient light of *E* lux is a world of strength *E* / (π · 683), its sky's color above the horizon, its
    ground's below (a surface facing up then receives *E* · sky, as in Fresnel);
  - emission of *L* cd/m² multiplies the material's emission strength by *L* / 683;
  - an exposure of EV100 is Blender's exposure log₂(683 / 1.2) − EV100.

  Measured in Cycles (Blender 4.5): a white Lambert surface under a sun of strength 1 sends 1/π, a world of strength
  1 and color 1 lights it to 1, a point of 1 W at 1 m to 1/(4π²) within 1 %: exactly Fresnel's formulas at 683.
- **Differences by design are written, not fixed**: what the engine leaves out on purpose (light bouncing, shadows
  of what the camera does not see, a range on point lights) shows in the test as it is, and
  [rendering.md](../architecture/rendering.md#light-test) lists it. Wrong things found are fixed in the issue when
  small, opened as M8 issues otherwise.

## Consequences

- A light set in Blender converts to the engine's units by a rule, and back: an artist lighting a scene in Blender
  to try a mood can carry its numbers over.
- Each light added to the engine (spot and area lights, #182) adds its shots to the test and its conversion to the
  script; each change to lighting can be checked against the reference by running the demo and the command again
  (about 4 s of Cycles per capture on the reference GPU).
- The comparison is only as good as the sprites: a capture compares the engine's lighting of sprites rendered from
  one direction with Cycles lighting the models themselves. What differs because sprites are pictures (shadows in
  screen space, hidden faces) is part of the result, not a flaw of the test.
- The renderer gains a development-only capture; release builds keep their surface as it was.

## Rejected alternatives

- **Comparing by eye, side by side**: the difference image and its numbers find what eyes miss (a 5 % shift of
  brightness, a shadow a few pixels longer), and say whether a change improved things.
- **Blender's own units in the engine** (watts): lumens and lux are what lamps and skies are described in, and
  ADR 0043's exposure works in them; Blender converts, once, in the script.
- **Rendering the reference with EEVEE**: it approximates as the engine does, so agreeing with it would prove
  little; Cycles is the ground truth, and with bounces off it computes exactly the light the engine computes.
- **A screenshot of the window by the operating system** (as used to check demos so far): it includes the window's
  frame and whatever overlaps it, depends on the platform, and cannot be synchronized with a given frame.
