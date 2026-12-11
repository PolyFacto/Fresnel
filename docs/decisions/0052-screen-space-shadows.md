# 0052 — Screen-space shadows, each sprite's thickness from a back depth layer

- **Status**: Accepted; the placement in the lighting pass, `Shadows::is_enabled` and `Shadows::steps`, and the
  directional light always casting shadows, superseded by [ADR 0053](0053-shadow-pass.md); "what the camera does not
  see casts nothing" amended by [ADR 0054](0054-shadows-of-hidden-casters.md) (casters hidden behind one nearer
  surface cast their shadows); "no 3D proxy shapes for now" superseded by [ADR 0061](0061-shadow-meshes.md) (what a
  static model renders and collides casts through its shadow mesh, into shadow maps)
- **Date**: 2026-12-10

## Context
Pre-rendered sprites exist only as seen from the camera ([ADR 0004](0004-pre-rendered-2-5d-sprites.md)): the
classic shadow map, the scene drawn from each light, has nothing to draw. Without shadows, every light passes
through walls and pillars ([ADR 0043](0043-deferred-lighting-and-light-units.md)). Milestone M5 was to choose a
technique by prototypes ([issue #82](https://github.com/PolyFacto/Fresnel/issues/82)), among:

- **screen-space shadows**: each pixel looks towards the light through the depth the G-buffer holds;
- **3D proxy shapes** drawn into shadow maps: a simplified mesh per asset, exported from Blender;
- **both**: proxies for the static scenery under the sun, screen space for characters and contact.

Constraints: the founder makes the art alone, and every step added to making an asset costs every asset of every
game; animated characters would need their proxies posed by their skeleton in the engine, which draws no 3D mesh
and plays no skeleton today; the minimum tier is a GTX 1050 Ti at 60 FPS ([ADR 0011](0011-hardware-targets.md)).

The founder chose screen space alone at the start, for the asset workflow, and confirmed it after seeing the
prototype next to the same scene rendered in Blender with exact shadows (the shapes of the shadows agree; fine
detail, such as a brazier's legs under a low sun, is lost).

## Decision
- **Shadows found in screen space**, in the lighting pass for now: from each pixel, nudged along its normal, a way
  towards the light (`Shadows::sun_reach_m` long under the directional light, up to the light for a point light)
  is projected onto the screen and read at `Shadows::steps` points, each moved by a noise of the pixel and of the
  frame; a point inside what the screen shows there, behind its front by more than a bias and less than its
  thickness, is in shadow.
- **The directional light always casts shadows; a point light when `casts_shadows`** (`PointLight::with_shadows`),
  off by default: shadows cost a way per light per pixel, and most small lights do not need them.
- **Each sprite's own thickness, from a back depth layer** that the Blender render script renders automatically:
  a second scene sharing the model, its camera on the far side facing the anchor, gives the farthest surface along
  the view at each pixel. Packed like the depth (16-bit PNG, BC4, mipmapped), half a byte more per pixel. The
  sprite pass writes the thickness, the back depth less the depth, into the ORM target's free alpha, as the square
  root of its share of 8 m (0: unknown). Plain sprites, which have no back, take `Shadows::thickness_m`.
- **Refused: one assumed thickness for every sprite.** Measured on the shadows bench: 0.5 m broke a pillar's shadow
  under a low sun and lost a brazier's, 2 m turned a brazier's legs and barrels into walls. It costs less (one
  texture read per point instead of two), which the next step recovers otherwise.
- **Refused: the first back face** (one render with front faces transparent) as the back: a hollow bowl's back was
  its own wall, a few centimeters behind its front, and its shadow vanished.
- **Refused: a noise shared by every pixel**, which reads far faster (neighboring pixels read neighboring texels):
  with few steps the shadows show as rows of copies, which the temporal anti-aliasing's clipping does not blend.

## Consequences
- Every sprite casts shadows with no work for the artist: characters animated as they are drawn, scenery, props.
  Sprite renders take 3 to 5 % longer, packed sprites 9 % more memory.
- **What the camera does not see casts nothing**: a caster out of the screen or hidden behind another, and shadows
  are at most `sun_reach_m` long. Hollow shapes count as filled. Games must be designed with it; 3D proxies for
  the static scenery can be added later beside screen space, through a new decision, if a game needs long shadows
  from out of view.
- **The prototype is not shippable as it is**, which [issue #83](https://github.com/PolyFacto/Fresnel/issues/83)
  addresses: grainy shadow edges and thin casters flickering as they move; a cost of 0.6 ms at 1080p and 4.4 ms at
  4K on the reference GPU for 24 steps ([performance.md](../performance.md#screen-space-shadows-82-december-2026)),
  about 12 ms at 1080p on the minimum tier. The planned answer: a pass of its own at half resolution, reading one
  texture holding the depth and the thickness, its result smoothed in space (within the edges of what the screen
  shows) and in time (its own history, reprojected through the motion), and the presets' options.
- `Shadows` holds the look (`thickness_m`, `sun_reach_m`) and, until #83 moves them into `RenderQuality`, the
  cost (`is_enabled`, `steps`).
- The `Thickness` debug view shows what each pixel holds.
