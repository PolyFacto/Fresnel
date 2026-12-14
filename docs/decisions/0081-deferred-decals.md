# 0081 — Deferred decals: boxes changing the G-buffer after it is filled, a stencil mask, textures rendered from above

- **Status**: Accepted
- **Date**: 2026-12-13

## Context

[Issue #102](https://github.com/PolyFacto/Fresnel/issues/102), M8. The founder wants marks laid on the world: scorch
marks, cracks, puddles, magic circles. They must wrap over the ground and the walls, be lit like the stone under
them and leave characters alone. [rendering.md](../architecture/rendering.md#pipeline-stages) sketched deferred
decals after the G-buffer pass; the issue asks this record to settle what they change, what they land on, how they
are made and what they cost, before the same issue builds them.

What constrains it:

- **The G-buffer** ([ADR 0042](0042-gbuffer-pass.md)): albedo (`Rgba8UnormSrgb`, alpha unused), normal and motion
  (`Rgba16Float`: the world-space normal in octahedral mapping in red and green, the screen motion in blue and alpha),
  ORM (`Rgba8Unorm`: ambient occlusion, roughness, metallic; in alpha the thickness the shadows read), emission
  (`Rg11b10Ufloat`, no alpha), depth (`Depth32Float`). Four color targets already take the bytes a GPU draws into at
  once: nothing can be added to them.
- **Sprites carry a depth per pixel**: the world position of every pixel is known after the G-buffer pass, as in a
  3D engine. Their normals come from Blender, with the fine relief of the model.
- **Every draw into the G-buffer must write its motion**, or the temporal anti-aliasing smears it
  ([ADR 0050](0050-temporal-anti-aliasing.md)).
- **The look is the game's, the cost the player's** ([ADR 0051](0051-quality-presets.md)); the Low preset holds
  60 FPS on GTX 1050 Ti-class GPUs ([ADR 0011](0011-hardware-targets.md)).
- **Simulation and presentation stay apart** ([ADR 0012](0012-multiplayer-ready-architecture.md)).
- **Entities have a `Position` and no rotation; what turns carries its own aim**, as spot and area lights do
  (`aim_heading_deg`, `aim_elevation_deg`, [ADR 0079](0079-spot-and-area-lights.md)). There is no entity hierarchy.
- **Choices per model are pack settings**, not Blender conventions ([ADR 0072](0072-per-asset-pack-settings.md)).

The founder chose two points (13 December 2026): animated sprites refuse decals by default, every other packed
sprite takes them, a pack setting changing it model by model; and the Low preset keeps decals' colors, roughness
and emission but not their relief, the number of decals staying the game's at every preset.

## Decision

### What a decal changes

- **A box in the world, drawn after the G-buffer pass**, in a pass of its own (`render.decals`). Each pixel the box
  covers on the screen reads the G-buffer's depth there, rebuilds the world position, brings it into the box's
  space, and is left alone outside the box. Inside, it samples the decal's layers at the position's two coordinates
  across the box and changes the G-buffer:
  - **albedo**: blended towards the decal's, by its coverage (hardware blending, in linear light);
  - **ORM**: ambient occlusion, roughness and metallic blended the same way; **the thickness in alpha is never
    written** (write mask), so the shadows stay the surface's;
  - **emission**: **added**, the decal's emission layer times its `emission_nits` times its coverage (embers in a
    scorch, a glowing circle); a decal does not darken what glows under it;
  - **normal**: the decal's relief **laid over the surface's** (below); **the motion in blue and alpha is never
    written** (write mask): the decal lies on the surface and moves with it, so the surface's motion is its own.
- **Everything after sees the decal as the surface**: the shadows, the lighting, the height fog, the bloom, the
  temporal anti-aliasing. None of them changes. Decals write neither depth nor thickness: they never change a shape,
  only how it looks.
- **The coverage** is the albedo's alpha, **graded** for decals (a scorch fades at its edges; sprites' alpha stays
  0 or 1), times the decal's opacity, its fade (below) and the angle fade (below). A decal's component can weigh
  each layer from 0 to 1 (`albedo`, `normal`, `orm`, 1 by default): a puddle keeps most of the floor's color and
  brings its smoothness and its flat normal; a crack brings mostly its relief.
- **The relief**: the decal's normals are rendered in its own space (below); in the pass they become the world's by
  a frame built on the surface: the surface's normal, and the box's horizontal axis projected on the surface. A crack
  laid on a wall keeps the wall facing where it faces, its edges catching the light from the side. The surface's
  normal is read from **a copy of the normal and motion target**, made after the G-buffer pass in frames that draw a
  decal (8 bytes a pixel, 16.6 MB at 1080p, made the first time a decal is drawn and kept), since a pass cannot read
  the target it draws into. The pass writes the blended normal, `normalize(mix(surface, decal, coverage))`, in place
  of the surface's: normals are not blended by the hardware, whose linear mix of octahedral values breaks where
  normals cross the horizon (walls).
- **Order**: decals draw oldest first, so the newest shows on top where two overlap. Their colors blend over each
  other; **their relief does not**: each reads the surface's normal before any decal, so where two decals with
  relief overlap, the newer one's replaces the older's.
- **The angle fade**: a box projects along one axis; a surface turned nearly parallel to it would stretch the
  texture into streaks. The coverage fades from full to none as the surface turns from 70° to 85° away from facing
  the projection, and surfaces turned away from it (their back, from the projection's side) take nothing. The two
  angles are constants of the pass, not settings, until a game needs otherwise.

### What a decal lands on

- **A stencil mask**: the depth target becomes `Depth32FloatStencil8` (the same depth, 8 bits of stencil). The
  G-buffer pass writes 1 in the stencil under every sprite taking decals, 0 elsewhere; the decal pass tests it. No
  pixel of a sprite refusing decals runs the decal's shader.
- **Which sprites take decals**: a pack setting, `decals` (`true` or `false`), recorded in the packed sprite. Left
  out: **`false` for a model rendered with animations** (characters), `true` for a static model. A barrel that must
  stay clean says `decals: false`; an animated door that should keep its scorch says `true`. Plain sprites (a PNG or
  made in code: flat billboards, markers) never take decals: a box projected on a billboard shows at the billboard's
  one depth.
- **The G-buffer pass draws taking and refusing sprites in separate draw calls**: the stencil's value is set per
  draw call, so the sprites' sort key gains that bit, after the material; a page shared by both kinds (an animated
  sprite and a static one never share a page) makes at most one more draw call.
- **The GPU feature `DEPTH32FLOAT_STENCIL8` becomes required**, as block compression and `RG11B10UFLOAT_RENDERABLE`
  are ([rendering.md](../architecture/rendering.md#gpu-choice)): Direct3D 12 always has the format, Vulkan on every
  desktop GPU of our targets (NVIDIA, AMD, Steam Deck's RADV, Intel). The passes reading the G-buffer's depth read
  it through a view of its depth alone.
- **The decal pass reads the depth while testing the stencil**: the depth target is attached read-only (depth and
  stencil), and sampled at the same time, which WebGPU allows for read-only attachments.

### How a decal is placed

- **A component, `Decal`**, on an entity whose `Position` is the box's center:
  - `sprite`: the `Handle<PackedSprite>` of the decal's texture (below);
  - `aim_heading_deg`, `aim_elevation_deg`: the projection's direction, as a spot light is aimed: −90° straight down
    (the default), 0° level. The image's top faces the heading when it lies flat, and turns up as the aim rises: aimed
    level, the image stands upright, its top up;
  - `scale`: the image's size against its size in Blender (1 by default); the box's width and length are the image's
    in meters;
  - `depth_m`: how far the box reaches along the projection, half before its center, half beyond (1 m by default):
    a scorch laid flat reaches 0.5 m up and down, catching the steps of uneven ground but not a ceiling;
  - `opacity` (1), the layers' weights (above), `emission_nits` (0, as sprites);
  - its life: `fade_in_s` (0), `lifetime_s` (`None`: it stays until removed), `fade_out_s` (0).
- **Across a floor and up a wall**: a box aimed down covers the floor and fades on the wall (the angle fade); aimed
  at 45° towards the wall, it covers both, each stretched by √2 along one direction, which suits organic marks. The
  editor's gizmo (#189) aims it like a spot light.
- **A decal moves with what it lands on when the game moves it**: there is no hierarchy to attach it. Moving its
  `Position` with the surface's, at the same ticks, keeps it in place on the screen, and the surface's motion is the
  decal's (above). A hierarchy, when one comes, would do it for the game.
- **Life and limit, in the simulation**: a tick system ages decals with a lifetime, fades them out at its end and
  removes them; a resource, `DecalLimit` (256 by default, the game's), caps the decals with a lifetime: beyond it,
  the oldest start fading out at once, then are removed. Decals without a lifetime (placed in a scene: a magic
  circle) are never counted nor removed. Deterministic, ticks only; the presentation interpolates the fade between
  ticks.
- **Each frame**, a presentation system gathers the decals whose box meets the view, in age order, with their
  interpolated position and fade, into an instance buffer kept from frame to frame (one box transform, the frame's
  place in its page, the weights, the emission): consecutive decals sharing a page make one draw call of instanced
  boxes.
- **Scene files and Luau**: `Decal` as an engine component, its default fields left out; scripts spawn it like any
  component (a scorch under the cursor on a click).

### How a decal is made

- **In Blender, as a model**: a plane (or several) lying at z = 0 around the origin, its material a Principled BSDF:
  base color, roughness, metallic, a normal map or a bump for the relief, emission, and **alpha** for the coverage.
  The plane's extent is the decal's size in meters.
- **A pack setting, `decal: true`**, says the model is a decal: `render` renders it **from straight above**, one
  direction, its image's top facing +Y, at the project's pixels per meter, supersampled as sprites are; it renders
  the albedo with its alpha graded, the normal (in the decal's space: Z up out of the plane), ORM and emission, and
  neither depth, back depth, collision nor shadow mesh. A decal model with animations is refused (animated decals:
  later).
- **`pack`** packs it like a sprite (trimmed by its alpha above zero, mipmaps, compression) into pages of its four
  layers, the description marked `decal: true`; the albedo's alpha is kept as rendered, not cut at one half. A decal
  is drawn with `Decal`, never `AnimatedSprite`, and the reverse: each refuses the other's sprites with a warning.
- **Test content**: `fresnel_tools test-scene` adds a scorch mark made of primitives and Blender's noise (dark
  albedo, a ragged graded edge, matte, a few embers in emission), so that the pipeline and the demo need no game's
  art.

### Cost and presets

- **The pass**: per decal, the pixels its box covers on the screen, each reading the depth, the stencil, the normal
  copy and the decal's four layers. The copy: 0.03 ms at 1080p on the reference GPU (estimated: 33 MB read and
  written), about 0.3 ms on a GTX 1050 Ti.
- **`RenderQuality::decal_relief`**: `true` at Medium, High and Ultra; **`false` at Low**: no normal copy, normals
  left as the surface wrote them, the angle fade's surface normal rebuilt from the depth's screen derivatives (good
  enough to fade a decal, not to light relief). The number of decals stays the game's at every preset: a preset
  never changes what the scene holds.
- **Memory**: the normal copy at Medium and up (16.6 MB at 1080p, 66 MB at 4K), counted in the presets' memory;
  the stencil, 1 byte a pixel or the padding the driver gives it (up to 4: 8 MB at 1080p), counted with the
  G-buffer.
- **Measured** in `performance.md` by the implementation: the pass with 256 scorch marks on the showcase, at each
  preset, 1080p and 4K.

### Debugging

- The debug view gains **`Decals`**: the picture, each decal's box drawn in lines (the projection's axis brighter),
  and the pixels refusing decals tinted. The profiling overlay counts the decals drawn and their draw calls.

### As built

[Issue #102](https://github.com/PolyFacto/Fresnel/issues/102) built the decision, amending it on these points:

- **A flag per page, not a bit of the sort key.** The G-buffer pass sets the stencil's reference whenever a batch's
  value changes. Every page of a sprite sheet records whether its sprites take decals; a sprite taking decals and
  one refusing them never share a page, since their sprites differ. The sort key and the batches stay as they were.
- **Two stencil values, not one.** Sprites taking decals write 1. Plain sprites and sprites refusing decals write 2.
  Nothing drawn stays 0. The pass tests for 1, and the `Decals` debug view tints the 2s. Without the second value it
  could not tell a refusing sprite from the background.
- **At Low, the surface's normal is read from the target itself, not rebuilt from the depth's derivatives.** The
  flat pipeline does not draw into the normal and motion target. It can therefore bind that target as a texture
  without a copy, so the angle fade uses the surface's own normal at every preset. Low keeps no copy of the normals,
  as decided.
- **The textures render every layer.** `render` renders a decal's model as any static model: its depth and back
  depth are flat, and the packed pages keep them. They are a few kilobytes, and the pipeline needs no second path.
  Collision and shadow meshes are not written, as decided.
- **No culling on the CPU.** The presentation system gathers every decal, oldest first. The GPU clips the boxes
  outside the view after their 36 vertices, which costs less than testing each box against the view on the CPU for a
  few hundred decals.
- **Names.** In Rust, durations end in `_secs` (`fade_in_secs`, `lifetime_secs`, `fade_out_secs`) and the aim is in
  radians (`aim_heading`, `aim_elevation`), as on the lights' components. Scene files write the aim in degrees
  (`aim_heading_deg`, `aim_elevation_deg`) and the durations as `fade_in_s`, `lifetime_s` and `fade_out_s`, the
  editor's unit for seconds, and leave out the fields still at their default. Scripts weigh the layers
  as `albedo_weight`, `normal_weight` and `orm_weight`. They name the decal's sprite by its path in the content, as
  scene files do: writing a path loads the asset. `fresnel_script` gained `asset_field` for that, which any
  component naming an asset can use.
- **The mip level** of each pixel comes from the box's size on the screen against its page's texels: the box's
  half sides in pixels are computed per vertex, and the level is computed per pixel. It is offset by the sprites'
  mipmap bias, so `MipmapBias` steadies decals as it steadies sprites.
- **The overlay** counts the decals drawn (`render.decals`). Their draw calls are counted with the frame's.

[Issue #189](https://github.com/PolyFacto/Fresnel/issues/189) brought decals into the editor:

- **A decal is laid by dragging its image** from the content browser into the scene view, as a sprite is placed:
  the editor knows a decal's image by its pack settings' `decal: true`. There is no menu entry: a decal without an
  image would draw nothing.
- **Its box is handled as a trigger zone's**, by the same gizmo: the knobs on its sides scale the image, keeping its
  proportions and its box's center; those on its ends set its depth. It turns with the selection's ring and is aimed
  with the spot lights' dome.
- **`DecalBox`, `DecalImage` and `decal_image` are public** in `fresnel_render`: the editor draws the box the GPU
  paints within from the decal and its image's size, read from the sprite sheets, and never computes it twice.

## Consequences

- Marks wrap over floors and walls of pre-rendered sprites, lit, shadowed and bloomed like the surface, at the cost
  of one pass and, from Medium, a copy of one target.
- Characters stay clean without the game doing anything; any model can change it in its pack settings.
- Every sprite pipeline writes the stencil; the sort key of sprites gains a bit; every pass reading the depth reads
  it through a depth-only view.
- A new required GPU feature: a GPU without it (none among our targets) would not start the game.
- Decals change a surface's look, never its shape: a crack has relief to light, not depth; it casts no shadow of its
  own.
- Where two decals with relief overlap, the newer one's relief wins; their colors blend.
- At Low, decals look flat under a grazing light: a crack shows as a dark line, not a groove.
- A decal moving with a surface is the game's to move, until the engine has a hierarchy.
- Rendered and packed sprites' descriptions gain `decal`; packed ones gain `decals`. Sprites packed before take
  their model's default when packed again; until then, a packed sprite without the field takes decals if it has one
  animation called `static`, as a static model gives.

## Rejected alternatives

- **The mask in the G-buffer** (the albedo's unused alpha): the decal pass cannot read a target it draws into; a
  copy of the albedo would cost what the stencil saves, every frame.
- **Decals applied in the G-buffer pass** (Unreal's DBuffer: decals drawn first into targets of their own, every
  sprite blending them in): 12 more bytes a pixel, three more reads in every sprite's shader even without decals,
  and a second drawing of the world's depth first, which pre-rendered sprites do not have.
- **Decals applied in the lighting pass**, listed by tile as lights are (clustered decals): no pass added and no
  copy, but every decal's textures readable from one shader needs bindless textures or one atlas of every decal,
  neither on all our targets; and every lit pixel would loop over the tile's decals, decal or not.
- **The relief always from the depth's derivatives**: no copy at any preset, but derivatives at a pixel's 2 × 2 block
  see the texel steps of the sprite's depth and break at silhouettes; the surface's own fine relief would be lost
  under a translucent mark.
- **Normals blended by the hardware**: wrong where normals cross the horizon of the octahedral mapping, which is
  every wall.
- **Decals as flat sprites laid on the ground**: they do not wrap over a step or up a wall, and a flat card at one
  depth cuts through uneven ground.
- **A projection along the view**: no stretch at all on the screen, but the mark ignores the surface's shape, the
  same blot on a floor or a corner. Aiming the box along the view gives it when wanted.
- **Fewer decals at Low**: the scene would change with the preset ([ADR 0051](0051-quality-presets.md)).
- **Decals receiving by entity** (a component refusing them): which models refuse is the model's, the same in every
  scene; a component can come if a game needs one prop of a kind to differ.
- **A decal collection in Blender, or a naming rule**: the founder prefers settings per model.
