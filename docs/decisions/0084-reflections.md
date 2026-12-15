# 0084 — Reflections: mirror rays through the screen, blurred by roughness; the ambient light by place elsewhere

- **Status**: Accepted; how much of a reflection is laid and the roughness reflections fade out at set by place on
  2026-12-15 ([Amendment](#amendment-2026-12-15-issue-249)); how a ray is walked, what it takes where it enters
  from behind, and the thickness of what casts by its mesh changed on 2026-12-15
  ([Amendment](#amendment-2026-12-15-issue-248))
- **Date**: 2026-12-14

## Context

[Issue #192](https://github.com/PolyFacto/Fresnel/issues/192), the first of M9. The vision asks for reflections on
metal, wet floors and water; [rendering.md](../architecture/rendering.md#pipeline-stages) planned environment probes,
screen-space reflections and planar reflections. Pre-rendered sprites exist only as seen from the camera
([ADR 0004](0004-pre-rendered-2-5d-sprites.md)), which rules some of it out, so each choice was tried before it was
written down: a throwaway prototype, on the branch `proto/192-reflections` (never merged), in the light test scene
of [ADR 0078](0078-light-test-against-blender.md), the showcase's nave and the mini golf's crypt, next to Cycles
rendering the same shots with one glossy bounce.

What constrains it:

- **The camera is orthographic**: a straight way in the world is straight on the screen *and* in the depth buffer.
  A ray is walked by plain interpolation, with no perspective to correct.
- **In isometric, what a floor reflects is what the camera sees**: a floor's mirror ray goes up the screen and away
  from the camera, and meets the faces turned towards the camera.
- **Low and Medium have no temporal anti-aliasing** ([ADR 0051](0051-quality-presets.md)): nothing after the
  reflections averages a noise over frames there.
- **A still picture must not change, a panning one must only move**
  ([Steadiness](../architecture/rendering.md#steadiness)), measured by `fresnel_tools steadiness`.
- **The Low preset keeps its target** on GTX 1050 Ti class hardware ([ADR 0011](0011-hardware-targets.md)), about
  a twentieth of the reference GPU.
- **A non-metal reflects little**: seen from 30° above the horizon, a polished non-metal (wet stone, water) sends
  back about 7 % of what it mirrors (Schlick's Fresnel; Cycles shows the same). In a dark place only what glows or
  is brightly lit shows in it: the fires, the ball. Polished metal reflects at full strength.

## Decision

### Screen-space reflections

- **A pass of its own, before the lighting**, after the shadows. It reads the G-buffer and **the light buffer as
  the previous frame left it**, found through the motion the G-buffer holds at the place a ray hits; the lighting
  then reads its result. Reading the previous frame costs no copy (the light buffer still holds it when the pass
  runs, with or without the temporal anti-aliasing), brings what a reflection itself reflects for free, and under
  the temporal anti-aliasing reads light already steadied. Reflections are a frame late: a lag the prototype's demos
  did not show, which #193 checks on the rolling ball.
- **The lighting takes it as its environment's reflection**: where a ray found something, its light stands for the
  ambient light's reflected term, by how far it can be trusted (0 to 1), weighed as that term is (Karis's fit of the
  environment's reflection, the surface's reflectance); elsewhere the ambient light's reflection stays, as today.
  Direct light and its highlights do not change. The fog and the exposure apply after, as to the rest of the
  lighting. The previous frame's light is divided by the exposure it was multiplied by.
- **One mirror ray a pixel**: the view reflected about the surface's normal, started 2 cm off it, walked for
  `reach_m` (12 m in the prototype) or to the screen's edge, in `steps` depths read along it, crowded near the pixel
  (the `n`-th of `N` at `(n / N)^1.6` of the way: a prop's reflection must touch its foot). A step lying behind what
  the screen shows there by more than 2 cm **has entered it** if it lies before its back: the thickness the
  G-buffer holds ([ADR 0052](0052-screen-space-shadows.md)), `Shadows::thickness_m` where it is unknown, and at least one
  and a half times the step's own length, so that what casts by its mesh and holds no thickness
  ([ADR 0061](0061-shadow-meshes.md)) is still entered from its front. Five halvings then find where it entered.
  Behind something by more, the ray goes on behind it.
- **What a ray entered away from its front gives its front's light**: the underside of a ball, the back of a prop.
  Sprites hold nothing else; for what glows evenly (the ball) it is right, elsewhere it is plausible.
- **Rough surfaces: the mirror rays gathered over a disk, no noise.** A second pass, at the screen's resolution,
  gives each pixel the rays of twelve pixels around it and its own, those started from its surface (within 5 cm of
  its plane, their normals within 26° of its own), over a disk as wide as its roughness' lobe is at the distance of
  what the rays hit: `0.57 × alpha × distance`, in pixels (a meter is as many pixels anywhere on an orthographic
  screen). A foot's reflection stays sharp where it touches the floor and blurs away from it. A ray far brighter than
  the others weighs no more than they do (`1 / (1 + luminance)`).
- **Rays drawn from the roughness' lobe are refused**: one ray a pixel drawn from GGX's visible facets each frame
  and averaged over neighbors and frames was tried against it, on a metal floor of roughness 0.3. Share of the
  pixels varying by 4 levels of 255 or more over 32 frames, 1280 × 720 (0.42 %, 3.06 %, 0.05 % and 0.60 % without
  reflections):

  | | Mirror rays over a disk | Drawn rays, the temporal anti-aliasing alone | Drawn rays, a history of their own |
  |---|---|---|---|
  | Temporal anti-aliasing, still camera | 0.49 % | 9.72 % | 1.32 % |
  | Temporal anti-aliasing, panning | 3.52 % | 15.00 % | 5.17 % |
  | FXAA, still camera | 0.06 % | 20.10 % | 11.57 % |
  | FXAA, panning | 1.25 % | 21.52 % | 13.49 % |

  Drawn rays need the temporal anti-aliasing and a denoiser of their own to stand still, and Low and Medium have
  neither. Mirror rays without noise are as steady as no reflections. A disk turned by a noise of the pixel, also
  tried, shimmered as the camera moved without the temporal anti-aliasing (13.51 %): the disk does not turn.
- **A surface's fine relief is smoothed for its reflection.** The stone floor's normals change from pixel to pixel;
  a mirror ray a pixel then breaks a fire's reflection into sparks that flicker as the camera moves (the founder saw
  it in the nave). The pass averages the normals of the 3 × 3 pixels around, two pixels apart, that face the same
  way; the ray reflects about that mean, and their spread widens the lobe (Kaplanyan and Hill, "Filtering
  Distributions of Normals for Shading Antialiasing", 2016: `alpha² += min(2 × spread, 0.18)`), so the disk grows
  with the relief. Panning, every light on under the moon, a floor of roughness 0.15, pixels varying by 4, 8 and 16
  levels or more:

  | | 4 | 8 | 16 |
  |---|---|---|---|
  | No reflections | 1.11 % | 0.30 % | 0.08 % |
  | Rays at full resolution, before | 1.57 % | 0.46 % | 0.14 % |
  | Rays at full resolution, smoothed | 1.32 % | 0.38 % | 0.11 % |
  | Rays at half resolution, before | 2.10 % | 0.93 % | 0.36 % |
  | Rays at half resolution, smoothed | 1.53 % | 0.44 % | 0.12 % |

  The reflection of a bumpy polished floor is smoother than Cycles', which ripples with the relief: by design.
- **What fades a reflection out**: the roughness, from 0.4 to nothing at 0.6 (beyond, the lobe is so wide that the
  ambient light stands for it); the screen's edges, over 8 % of the screen from each, so that panning brings
  reflections in smoothly; a ray leaving the screen, entering nothing, or hitting what was off the screen at the
  previous frame finds nothing. Rays turned towards the camera (a wall, the near side of a ball) mostly leave the
  screen or meet nothing, and needed no fade of their own.
- **The shadows' hidden layer is left out** ([ADR 0054](0054-shadows-of-hidden-casters.md)): it holds depths, not
  light, so it could only tell a ray that something unseen stands in its way, and the pass would then depend on the
  shadows being on. No leak that it would stop showed in the light test scene. [#193](https://github.com/PolyFacto/Fresnel/issues/193)
  may read it if one does.
- **Next to Cycles** (one glossy bounce, the floor given the same roughness and metallic): reflections stand at the
  same places, as bright, and blur alike with the distance; Cycles' ripple with the floor's relief and show what the
  camera does not see (the pillars beside the metal ball).

### Where the screen has nothing: the ambient light, by place

- **The ambient light's reflection stays what a surface reflects where no ray found anything**: its sky above the
  horizon, its ground below, blurred by the roughness, as today.
- **The ambient light becomes a thing of the place**: a volume ([ADR 0080](0080-volumes-and-post-processing.md))
  may carry an ambient light (sky, ground, illuminance), blended across its margin with what lies around it, per
  pixel from the pixel's place, as the fog is. A crypt's metal reflects the crypt's darkness, a courtyard's the sky,
  and both are lit by their own ambient light, which they were not. It needs no bake, shows as it is edited, and is
  [#194](https://github.com/PolyFacto/Fresnel/issues/194)'s work.
- **Environment maps rendered in Blender are not made for now.** They were tried: the light test scene rebuilt in
  Blender from a capture's description, as the light reference does, rendered as a panorama from one point (4 s),
  blurred for six levels of roughness (256 × 128 texels each, 1.5 MB in half floats) and read by the lighting where
  rays find nothing. On the polished metal ball, rays alone already show the test model, the brazier and the lamps'
  highlights as Cycles does; the map adds the pillars standing off the ball's side, and a second, shifted image of
  what the rays show (a map is right from one point only). It would also cost a bake to run again whenever a level
  or its lights change, wrong reflections until then, and an export of every level to Blender, which only the light
  test demo has. The founder chose the ambient light by place (2026-12-14). They come back when a game has large
  mirror-like metal whose reflections matter off the screen; the prototype's bake is the way.

### Water

- **No technique of its own in v1**: no hole has water yet, and nothing was prototyped. Water is a flat, smooth
  surface (a decal or a sprite of roughness near 0.05 and a flat normal), so the screen-space reflections show in it
  what stands around it, and the place's ambient light where the screen has nothing; ripples are its normals
  moving, which bend the rays.
- **Sprites drawn flipped over the water's plane are refused for now**: they would show the reflection of what
  leaves the screen and of what the camera hides, but need a second drawing of the sprites, their depth mirrored,
  and one more path through the lighting for a surface no game has. [#195](https://github.com/PolyFacto/Fresnel/issues/195)
  stays "only once a hole has water", and reopens this if rays alone leave a pond's reflections cut at the screen's
  edge too visibly.

### Cost

Measured as the quality presets were ([performance.md](../performance.md#quality-presets-81-december-2026)): the
showcase's round, reference GPU, the prototype's two passes together, in milliseconds a frame. "Whole floor": the
nave's floor given a roughness of 0.15, every pixel of it casting a ray, the worst a level can ask. "As it is": the
nave's own materials, where only the metal balls and the braziers' bowls are smooth enough.

| Rays | 1080p, whole floor | 1080p, as it is | 4K, whole floor |
|---|---|---|---|
| Full resolution, 32 steps | 0.50 | 0.28 | |
| Half resolution, 32 steps | 0.30 | 0.14 | 1.31 |
| Half resolution, 16 steps | 0.29 | | |

The whole GPU frame at High without reflections took 0.88 ms at 1080p and 3.72 ms at 4K in the same runs: with the
whole floor reflecting, rays at half resolution add a third to it, at full resolution more than half. Passes differ by
up to 30 % between runs on this barely loaded GPU; each figure is the mean of the four presets' laps.

- **Steps hardly count; the resolution does**: 16 steps against 32 save 0.01 ms, half resolution against full
  saves 0.20 ms. Refining by halvings finds the same place from fewer steps, and what is paid is paid per pixel
  whatever its ray does: the smoothing of the relief and the gathering.

- **The player's setting**: `RenderQuality::reflections`, `None` or a `ReflectionQuality` (the rays' resolution,
  half or full, and `steps`), as the shadows' ([ADR 0053](0053-shadow-pass.md)):

  | | Low | Medium | High (default) | Ultra |
  |---|---|---|---|---|
  | `reflections`: resolution, steps | `None` | half, 32 | half, 32 | full, 32 |

  Low keeps the ambient light's reflection alone, as today: on GTX 1050 Ti class hardware, about a twentieth of the
  reference, rays at half resolution would take around 6 ms at 1080p with a whole floor reflecting, more than half of
  what Low's whole frame is thought to take there ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).
  Medium and High share one setting: #193 measured sixteen steps for Medium, which saved 0.02 ms at 1080p and
  misplaced the reflections of what stands high above a floor
  ([performance.md](../performance.md#screen-space-reflections-193-december-2026)).
- **Images**: the rays' light and trust (`Rgba16Float`) and their distance and widened roughness (`Rg16Float`), 12
  bytes a pixel of the rays; the gathered reflections (`Rgba16Float`), 8 bytes a pixel of the screen. 23 MB at
  1080p and 90 MB at 4K at half resolution, 41 MB and 166 MB at full; freed while the reflections are off.
- **The gathering pass is the larger half at half resolution**: it runs at the screen's resolution and rebuilds
  thirteen positions a pixel. [#193](https://github.com/PolyFacto/Fresnel/issues/193) measures it apart and trims it
  (fewer taps where the disk is under a pixel, the plane's test from depths alone).

### Data

- **No new layer, no wet mask**: a surface reflects by its roughness and metallic, which the G-buffer holds. A wet
  floor is a decal lowering the roughness and flattening the normal ([ADR 0081](0081-deferred-decals.md)), as the
  test scene's `puddle` does. #193 found that a decal's relief is laid over the surface's, never replacing it: a
  decal's pack settings gained `flattens: true`, which makes its normals stand on its own plane (still water, ice).
- **The scene's look**: a `Reflections` resource, as `Shadows` is: `reach_m`, how far a ray goes. An unknown
  thickness is the shadows' (`Shadows::thickness_m`). The roughness at which reflections fade is the engine's.
- **A debug view**, `Reflections`: the gathered reflections alone, grey where no ray found anything.
- **The reference**: `fresnel_tools light-reference` gains a way to render with one glossy bounce, for the shots
  that compare reflections; the direct light's shots stay as they are.

## Consequences

- **Polished floors, puddles and metal show what stands on and around them**, at the right place, steady on every
  preset that has them, with one setting for the player and one for the scene.
- **What the camera does not see is not reflected**: what is off the screen (a reflection is cut, faded, where its
  source leaves the view), what stands behind something else, the far side and the underside of things. Tall things
  near the top of the screen lose their reflection first.
- **Low has no screen-space reflections**: its puddles and metal reflect the place's ambient light and the lights'
  highlights only.
- **Wet stone reflects faintly, as it does**: about 7 % from the usual angle. A floor meant to mirror the scene is
  polished metal, or a material whose metallic the artist raises on purpose.
- **Fine relief on polished surfaces reads as blur in reflections**, not as ripples.
- **Reflections are a frame late** and take the fog between what they show and the camera, not the fog between it
  and the surface: neither showed in the prototype.
- **The wrong normals along the floor's sprite seams** ([#226](https://github.com/PolyFacto/Fresnel/issues/226))
  show as lines in a polished floor's reflections; the smoothing of the relief only softens them. #226 is fixed
  before #193.
- **The ambient light by place changes how every place is lit**, not only what it reflects: one more thing volumes
  carry, and an `AmbientLight` in a scene becomes the light of everywhere a volume says nothing.
- **No bake, no export of levels to Blender** in M9; environment maps wait for a game that needs them.
- **Issues refined**: [#193](https://github.com/PolyFacto/Fresnel/issues/193) (the two passes, the setting, the
  debug view, the reference with a glossy bounce), [#194](https://github.com/PolyFacto/Fresnel/issues/194) (the
  ambient light carried by volumes), [#195](https://github.com/PolyFacto/Fresnel/issues/195) (water as a smooth
  surface under the rays, flipped sprites only if they fall short).

## Rejected alternatives

- **Rays drawn from the roughness' lobe, averaged over frames**: closer to the exact reflection of a rough surface,
  but 12 to 22 % of the pixels vary without the temporal anti-aliasing, which Low and Medium lack (the table above).
- **The light buffer's mipmaps for rough surfaces**: a blur of the whole screen by level mixes what stands at
  different depths, and needs a chain of levels made each frame; the disk gathers only rays of the same surface.
- **Environment maps rendered in Blender, now**: tried, they add little to the rays on the test scene's metal, and
  cost a bake after every change of a level and an export of levels to Blender (above).
- **Environment maps made by the engine**: sprites exist only as seen from the camera; the engine cannot draw a
  place from another point.
- **Sprites flipped over the water's plane, now**: a second drawing of the scene for a surface no game has yet.
- **A wet mask in the G-buffer**: the four color targets are full ([ADR 0042](0042-gbuffer-pass.md)), and a decal
  lowering the roughness already says "wet".
- **The reflections added after the lighting, from the frame's own light**: they would miss the fog and the
  exposure the lighting applies, need the ambient light's reflection taken back out, and show one bounce only.

## Amendment (2026-12-15, issue #249)

[Issue #249](https://github.com/PolyFacto/Fresnel/issues/249). The decision above fixed the roughness reflections
fade at in the engine ("The roughness at which reflections fade is the engine's"): right next to Blender, but it left
no way to say "this crypt is damp, that hall is dry" without touching every model. The founder asked for the lever
Unreal's post-process volumes give (screen-space reflections: intensity, max roughness) while tuning the mini golf's
crypt.

- **Two fields of a volume's look** ([ADR 0080](0080-volumes-and-post-processing.md)), `PostProcess`'s
  `reflection_intensity` (0 to 1, 1 by default) and `reflection_max_roughness` (0 to 1, 0.6 by default), blended at
  the reference point as the exposure and the bloom are. The intensity multiplies how far a gathered reflection is
  trusted: the ambient light's reflection takes the rest. The fade still spans the last 0.2 of roughness under the
  max. Their defaults are constants beside `Reflections` (`DEFAULT_INTENSITY`, `DEFAULT_MAX_ROUGHNESS`), as the
  bloom's is beside `Bloom`.
- **A deliberate step away from the reference, by place**: Blender has no such settings. The defaults are what was
  compared with Cycles, and the light test keeps them.
- **The max roughness may go up to 1, with the same thirteen rays gathered.** More taps for the wider lobes were
  expected to be needed; measured, they are not: no blotches in the pictures, a still picture as steady, 1.13 % of
  the pixels varying by 4 levels or more for 0.72 % when panning, on small rough metal. What it costs is the rays of
  more pixels: 0.37 ms for 0.17 at 1080p at half resolution with every pixel reflecting
  ([performance.md](../performance.md#reflections-by-place-249-december-2026)).
- **By the reference point, not by pixel**: the settings hold for the whole screen, as Unreal's do. Per pixel, as the
  ambient light is, both passes would read the volumes; no game asks for two places reflecting differently in one
  view.
- **Not by material or by decal**: the roughness and a decal's layers already say that.

## Amendment (2026-12-15, issue #248)

[Issue #248](https://github.com/PolyFacto/Fresnel/issues/248). A flame's reflection in a puddle came out as blocks
that changed as the camera moved, where Cycles shows one glow. Two causes, and three points of the decision above
replaced ("One mirror ray a pixel": the `steps` depths spread along the ray, the thickness of at least one and a
half times a step; "What a ray entered away from its front gives its front's light"; "Steps hardly count").

- **A ray reads every pixel where it may meet something**, through a pyramid of the nearest depths (up to six
  levels brought down from the G-buffer's depth each frame, `R32Float`): in front of a square's nearest depth, it
  crosses the square in one stride; otherwise it reads a level finer, down to the pixels. Depths spread along the
  ray (32, crowded near the pixel) stood up to 30 pixels apart a meter and a half away: a flame 20 pixels wide was
  found by some rays and missed by their neighbors, and which ones changed with every pixel the camera moved.
  Walking every pixel without a pyramid was tried first, to tell the causes apart: as steady, and hundreds of
  depths a ray.
- **What casts its shadows by its mesh is as thick as the assumed thickness** (`Shadows::thickness_m`), for the
  rays. Its thickness is left out of the G-buffer for the shadows' sake ([ADR 0061](0061-shadow-meshes.md)), and the
  thickness of one and a half times a step, which stood in for it, goes with the steps. This was the second cause:
  the brazier's bowl was hollow to the rays passing under it, which brought back the fire above. Everything is 10 cm
  thick at least: the thickness held along a silhouette falls to nothing.
- **A ray entering something from behind or below takes the light of the edge it went under**, not the light of
  its front at the pixel it comes into: under a brazier's bowl, the bowl's dark rim instead of the fire seen from
  above. Cycles shows the underside dark there.
- **`steps` becomes the most depths a ray reads, 128 on every preset.** Most rays read a few tens; those running
  along the silhouette of something nearer cannot stride over it and would read hundreds. Past half its depths, a
  ray hurries: each read takes it at least as far as reaching its end with those left asks, pixels unread, as every
  ray did before. Without it, whole columns of rays beside a character's arm found nothing on one frame and the
  wall on the next. Behind something beyond its back, a ray strides a quarter as far as it has gone so.
- **Refused: keeping the true back of the models casting by their mesh** in this change. It is what would stop an
  overhanging model's reflection from reaching down to its feet (its back is the assumed half meter), and it
  changes what the sprites hold and what the shadows read: a change of its own, if a game's props ask for it.
- **Measured** ([performance.md](../performance.md#reflections-rays-that-skip-nothing-248-december-2026)): the
  brazier's puddle and the whole picture, still, panning a pixel and drifting a pixel and a quarter between
  captures, before and after; the cost per preset at 1080p and 4K.
