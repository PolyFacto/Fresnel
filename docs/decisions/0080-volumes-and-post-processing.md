# 0080 — Volumes and post-processing: shapes as components, the look at the camera's focus, Blender's grading, fog by place

- **Status**: Accepted; the volumetric fog's grid amended on 2026-12-14 ([Amendment](#amendment-2026-12-14-issue-224))
- **Date**: 2026-12-13

## Context

[Issue #186](https://github.com/PolyFacto/Fresnel/issues/186), M8. The founder wants a place's mood to change as the
ball or the camera goes there: a crypt colder and darker, a lit clearing warmer, mist lying at the bottom of a pit,
torches glowing in it. [volumes.md](../architecture/volumes.md) sketched one generic system of shapes, blend margins
and priorities, reused by post-processing, fog, audio and triggers; nothing of it existed. This record fixes it
before #187 (volumes), #188 (post-processing by volume), #189 (the editor), #197 (height fog) and #198 (volumetric
lighting) write it.

What constrains it:

- **The look is the game's, the cost the player's** ([ADR 0051](0051-quality-presets.md)): volumes drive the look and
  never undo `RenderQuality`. The look today is three resources the games set in code: `Exposure`
  ([ADR 0043](0043-deferred-lighting-and-light-units.md)), `Bloom`'s intensity and levels
  ([ADR 0046](0046-physically-based-bloom.md)), `Tonemapping` ([ADR 0045](0045-tonemapping-and-dithering.md)); the
  mini golf's `look.rs` and the editor carry them by hand.
- **Blender is the reference** ([ADR 0078](0078-light-test-against-blender.md)): the founder grades in Blender and
  must see the same picture in the game.
- **Simulation and presentation stay apart** ([ADR 0012](0012-multiplayer-ready-architecture.md)): the simulation
  runs headless and deterministic at a fixed tick; what depends on the camera belongs to the presentation.
- **Entities have a `Position` and no rotation** ([ADR 0079](0079-spot-and-area-lights.md)): what turns carries its
  own heading.
- **Trigger zones exist** (`fresnel_physics`, [ADR 0060](0060-script-api.md)): boxes along the world's axes, tested
  each tick against each ball's center, reporting entering and leaving to scripts.
- **The Low preset holds 60 FPS** on GTX 1050 Ti-class GPUs and the Steam Deck
  ([ADR 0011](0011-hardware-targets.md)), estimated around 11 ms at 1080p today
  ([rendering.md](../architecture/rendering.md#quality-presets)).

The founder chose three points (13 December 2026): grading by sliders, the same as Blender's nodes, rather than a
lookup table made in Blender's compositor; the blend margin outside the shape drawn; and the polygon drawn on the
ground left for later.

A prototype settled whether the sliders can match Blender (not kept): known colors from 0 to 8 run through Blender
4.5's compositor headless, one render per color, read back as 32-bit floats, against candidate formulas in Python:

| Blender node | Formula found | Farthest from Blender |
|---|---|---|
| Color Balance, *Lift/Gamma/Gain* | `pow(linear(max(((srgb(x) − 1) (2 − lift) + 1) gain, 0)), 1 / gamma)`, `srgb` the sRGB encoding extended above 1; lift = base + color, gamma and gain = base × color, per channel | 0.05 % (Blender's own identity: 0.02 %) |
| Color Balance, *Offset/Power/Slope* | `pow(max(x slope + offset, 0), power)` on linear values | 10⁻⁷ |
| Color Balance, *White Point* | A 3 × 3 matrix: Bradford's adaptation from the input white to 6,500 K and tint 10, each white from Krystek's Planckian locus in CIE 1960 *uv*, the tint moving it across the locus by tint / 3,000 | 0.6 % (0.25 % typically), closed in #188: Blender 4.5 finds the white from Robertson's isotemperature lines (Wyszecki and Stiles' table, interpolated by mired), not Krystek's locus, and its RGB to XYZ matrix is IEC 61966-2-1's; the tint moves it along the interpolated isotherm. With those: 0.001 % |
| RGB to BW, then Mix (factor unclamped) | Saturation: `mix(luminance, x, saturation)`, luminance with Rec. 709's weights (0.2126, 0.7152, 0.0722) | Exact |

## Decision

### Volumes

- **A component, `Volume`**, on an entity whose `Position` places it, as lights are: scene files need no new section,
  scripts read and write it as any component, the editor lists it with the entity. Fields:
  - `shape`, a `VolumeShape`:
    - `Box { size_m, heading_deg }`: centered on the position, as a trigger zone, turned about the vertical by its
      heading (a room askew to the world's axes);
    - `Cylinder { radius_m, height_m }`: vertical, centered;
    - `Sphere { radius_m }`;
    - `Everywhere`: the **global volume**, no shape, its weight always 1.
  - `margin_m`: the blend margin, **outside the shape**: the weight is 1 inside, then falls to 0 over `margin_m`
    beyond it, by a smoothstep of the distance (no visible kink where the fade starts or ends). 0 is a hard edge. A
    crypt drawn on its walls is fully cold as soon as one enters, its mood starting a little before the door.
  - `priority`, an integer: volumes apply in priority order, the lowest first; equal priorities by entity, the
    smallest first, the same order on every run.
- **The polygon comes later**: a shape drawn point by point on the ground with a height, fitting a room of any
  outline, as [volumes.md](../architecture/volumes.md) first sketched it. A turned box covers the mini golf's rooms
  until then; the polygon will be one more `VolumeShape`, with its handles in the editor, nothing else changing.
- **What a volume brings is other components on the same entity**: `PostProcess` and `Fog` now, a reverb (audio) and
  an environment map (M9's reflections) later. `fresnel_volumes` knows shapes and weights, never what they carry:
  each user blends its own component.
- **A volume changes only what it names**: each field of `PostProcess` and `Fog` is optional. A crypt names its
  exposure and its grading; a pocket of mist inside it names only its fog, and leaves the crypt's grading alone.
- **Blending**: each field starts from the engine's default, then each volume naming it, in priority order, moves it
  towards its own value by its weight: `value = mix(value, volume's, weight)`. Global volumes therefore set the base
  (several may exist: the one of higher priority wins, a script spawning a red flash over everything is one more).
  Exposure blends in EV (each step the same), colors per channel, everything linear in its field.
- **The reference point**, a resource `VolumeReference`, per game: `CameraTarget` (the default: the point the view
  centers on) or `Entity(entity)` (its interpolated `Position`; the camera's target again if it is gone). The mini
  golf keeps the default: panning the view towards the crypt shows its mood before the ball is sent there.
- **Weights each frame**, in the presentation: one system computes every volume's weight at the reference point,
  into a resource listing the volumes of nonzero weight in priority order, contiguous, its storage reused (no
  allocation once warm). A few dozen volumes against one point: no spatial index.
- **The crate `fresnel_volumes`** (planned in [overview.md](../architecture/overview.md)): the shapes, their distance
  and weight functions, the weights' system, scene and script descriptions; on `fresnel_app`, `fresnel_ecs`,
  `fresnel_assets` and `fresnel_script`, never on `fresnel_render`. `fresnel_render` depends on it for the
  post-processing and the fog; `fresnel_audio` will.
- **Development builds draw the volumes** as debug lines (each shape and its margin), and the profiling overlay
  lists the weights at the reference point.

### Trigger zones stay apart

Trigger zones are the **simulation's**: tested every tick, against every ball, deterministic, reporting crossings
that gameplay acts on. Volumes are the **presentation's**: one point, the camera's, once a frame, a weight that
fades. Merging them would either make the simulation read the camera (breaking headless runs and replays) or make
volumes run twice for two kinds of answers. A script that cares where the ball is uses a trigger zone; one that
cares about the mood (the music turning sombre in the crypt) reads a volume's weight. If a trigger zone ever needs
a cylinder or a sphere, it takes `fresnel_volumes`' shapes instead of growing its own; the editor shares the box's
handles between them.

### Post-processing

- **Now**: exposure, bloom intensity, white balance (temperature and tint), color balance (lift, gamma, gain),
  saturation, vignette, film grain.
- **Later**: depth of field (a tilt-shift look would want it, with its own pass), chromatic aberration and
  distortion (no game asks), **automatic exposure**: [ADR 0043](0043-deferred-lighting-and-light-units.md) expected
  it with volumes; exposure set per volume and faded across margins gives the mini golf's dark holes what they need
  without the eye's adaptation lagging behind. It comes when a game moves between places too varied to set by hand.
- **Stays game-wide, in resources**: `Tonemapping` (the game's film, not a place's) and `Bloom`'s `levels` (its
  reach: its textures' size); `RenderQuality` is never touched.
- **`Exposure` and `Bloom`'s intensity move into volumes**: the post-processing blending writes the frame's values
  into one resource the renderer reads, each frame, from the volumes and the defaults; nothing else writes them. A
  game sets its look with a global volume, in its scene or spawned in code: one way to say it, edited in the editor.
  The mini golf's `look.rs`, the demos and the light test's light meter (which drives its global volume's exposure)
  move to it in #188.
- **Grading as Blender's nodes, before the tonemapper**, on the exposed light, in the output pass, in this order:
  1. the bloom blended in (as now);
  2. **vignette**: the light darkened towards the corners, as a lens does (before the film);
  3. **white balance**: Blender's Color Balance in *White Point* mode, its input temperature and tint (6,500 K and
     10 neutral), towards 6,500 K and 10: a 3 × 3 matrix the CPU computes once a frame from the blended values;
  4. **color balance**: Blender's Color Balance in *Lift/Gamma/Gain* mode, with its fields (each a base value and a
     color, as Blender shows them), so that numbers copy over one to one;
  5. **saturation**: mixed from Rec. 709's luminance, unclamped, as Blender's RGB to BW and Mix nodes; then
     brought to 0 at least (oversaturated colors go negative);
  6. the tonemapper; then **film grain**, animated noise of each frame on the encoded image, in the last pass that
     dithers (the output, or the edge anti-aliasing's), so that nothing smooths it.

  **Previewing in Blender**: in the compositor, an Exposure node at `log₂(683 / 1.2) − EV100` (the light test's
  rule, ADR 0078), Color Balance (*White Point*), Color Balance (*Lift/Gamma/Gain*), RGB to BW and Mix by the
  saturation; the view transform AgX with an exposure of 0. Grading the exposed light rather than Blender's raw
  render keeps a lift of 0.05 meaning the same in a crypt and in the sun, which Blender's raw values (lift and gain
  work on sRGB-encoded values) would not.
- **All of it in the output pass**: a few dozen instructions per pixel and no texture read but the grain's hash, no
  pass added; every preset keeps every effect. The output costs 0.025 ms at 1080p on the reference GPU today
  ([performance.md](../performance.md#bloom-80-december-2026)); #188 measures what grading adds.

### Fog

Fog is **spatial**, unlike the rest of post-processing: a pit's mist must show at its bottom when seen from the
clearing next to it, not only when the camera stands over it. Volumes carrying `Fog` are evaluated where the fogged
point lies, on the GPU: their shapes, margins and fog values in a buffer (the volumes in view, a few dozen at most),
the global ones the base, blended as above at each point.

- **The density field** (`Fog`: `density` per meter at `height_m`, growing below it and thinning above it over
  `falloff_m`, exponentially; `color`, the mist's albedo), shared by both kinds of fog below, in one WGSL file whose
  shape functions are tested against `fresnel_volumes`' Rust.
- **Height fog (#197), every preset**, in the lighting pass, no pass added: the camera being orthographic, the view
  ray's optical depth from far above down to a surface has a closed form, `density × falloff_m / sin(elevation) ×
  exp(−(z − height_m) / falloff_m)`, from the fog values at that point. It depends on the surface's height and the
  camera's elevation only: it stays still as the view pans. The light buffer gets `surface × T + mist × (1 − T)`,
  the mist lit by the ambient light (its color times the hemisphere's light). **No distance fog**: every point is
  equally far from an orthographic eye; measured from the camera's target, it would fade things in and out as the
  view pans. A side-view game would measure from a fixed plane of the world, when one comes.
- **Volumetric lighting (#198), Medium and up**: the same density in a grid of cells over the view (cells aligned
  with the screen, slices along the view between the depths the scene spans), each cell lit by the directional,
  point, spot and area lights, then accumulated towards the camera; it then replaces the closed form. Each frame
  moves the cells' sample points along the view by a fraction and blends with the previous frame's grid, reprojected
  (steady under the temporal anti-aliasing). The cells need **their own light lists**: the tiles' lists hold the
  lights reaching the surfaces a tile shows, not the air before them. **Shadows in the fog come from the shadow
  maps only** (static models' shadow meshes, the four channels): screen-space shadows know surfaces, not points in
  the air. A character casts no shaft; a light without a shadow channel lights the fog through walls.
  Grid per preset: off at Low, about 80 × 45 × 32 cells at Medium, 160 × 90 × 64 at High and Ultra, in
  `RenderQuality` (`volumetric_fog`, `None` off). Off, the closed form stands: the mist still veils, the torches
  glow through the bloom alone.

### Data

```ron
// The crypt: a box of 6 × 4 × 3 m, turned by 30°; colder, darker, its own mist.
(
    Position: (15.0, 6.0, 1.5),
    Volume: (shape: Box(size_m: (6.0, 4.0, 3.0), heading_deg: 30.0), margin_m: 1.0, priority: 1),
    PostProcess: (exposure_ev100: -0.5, temperature_k: 4500.0, saturation: 0.8),
    Fog: (density: 0.4, height_m: 0.3, falloff_m: 0.8),
)
// The scene's look: a global volume.
(
    Volume: (shape: Everywhere),
    PostProcess: (exposure_ev100: 0.0, bloom_intensity: 0.08),
)
```

- **Scene files**: `Volume`, `PostProcess` and `Fog` as engine components. A `Volume`'s margin and priority left out
  are 0; a field of `PostProcess` or `Fog` left out is not named. A global volume needs no `Position`.
- **Luau**: the three components read and written as any (`PostProcess[flash].saturation = 0`, a volume spawned
  with its shape); presentation scripts read `volumes.weight(entity)`, the weight at the reference point this frame
  (never the simulation's, which must not depend on the camera).
- **The editor** (#189): each shape's handles drawn as trigger zones' are (veiled faces, the footprint on the ground):
  face knobs and a heading ring for the box; radius and height knobs for the cylinder, radius for the sphere; the margin
  as a fainter outline with its own knob. The global volume has no handle, an icon in the entity list. The inspector shows each optional field with a
  box ticking whether the volume names it, color balance as Blender's base value and color. The scene view's focus
  is the reference point while editing: panning into the crypt previews it. A volumes overlay in the View menu.

### As built in the editor (#189)

[Issue #189](https://github.com/PolyFacto/Fresnel/issues/189) built the editor's part, amending it on these points:

- **The box turns with the selection's turning ring**, the one pieces and lights turn with, instead of a ring of its
  own: turning a group (the ring, or R) turns its volumes' boxes with it, around the group's gizmos.
- **The global volume's icon stands in the scene view's top row**, as the ambient light's does: it stands nowhere.
  The entity list names it "Global volume", the others after their shape ("Box volume").
- **The shape is picked in a list** in the inspector, through a hint any game can give its own enums
  (`FieldHint::choices`); each shape starts at the size New volume › gives it.
- **Ticking a field starts it at the engine's default** (`FieldHint::starts_at`), the value changing nothing, not at
  a blank zero: a saturation of 0 would turn the place grey the moment it is ticked.
- **The reference point while editing is the editor camera's target**, the view's center: the editor lends its
  camera to the edited world as the `Camera` resource each frame, which the presentation systems read. Nothing of it
  is saved.
- **A box's margin is drawn as the box grown by it**, its corners sharp, as the `Volumes` debug view draws it; the
  weight itself rounds them, which a handle need not show.
- **No new public API in `fresnel_volumes`.** The editor builds the saved forms through `SceneValue::of`, made public
  in `fresnel_assets` for it, and reads the post-processing's ranges from `PostProcess::TEMPERATURE_RANGE_K`,
  `TINT_RANGE` and `MAX_VIGNETTE`, made public in `fresnel_render`.

## Consequences

- The founder grades a place in Blender's compositor, against the same render, and copies the numbers; or slides them
  in the editor, previewed live. Lift and gain beyond 1 work on HDR values, as in Blender.
- The look moves out of the games' code into their scenes: `Exposure` stops being a resource games set, and every
  demo setting it changes (#188). The editor stops carrying the look by hand.
- A place's mood is one more entity, any shape, nested by priority; scripts change it like a light.
- Post-processing adds nothing to Low's budget worth counting; the height fog adds a few instructions to the
  lighting per pixel and a loop over the fog volumes in view; volumetric lighting is the one costly effect, off at Low
  (an estimate of 1 ms or more on those GPUs, over Low's 11 ms), measured in #198.
- What the volumetric fog leaves out, written in #198: shafts from screen-space casters (characters, `Decor`),
  shadows of lights without a channel.
- Volumes' shapes exist twice, in Rust (weights, editor) and in WGSL (fog), tested against each other.
- White balance's matrix was 0.6 % from Blender's at worst in the prototype; #188 found the rest (Robertson's
  isotemperature lines and IEC 61966-2-1's matrix, above): 0.001 %, checked by a test against Blender's own matrices
  (`post_process/blender_white_balance.py`).
- Audio's reverb and M9's environment maps follow the same pattern: a component next to `Volume`, blended by the
  weights.

## Rejected alternatives

- **A lookup table made in Blender's compositor**: every grading Blender can do, but each change a round trip to
  Blender, nothing to slide in the editor or for scripts to change; the founder chose sliders. A table can still be
  added after the sliders, as one more optional field.
- **Grading after the tonemapper** (on display values, as most engines' tables): not where Blender's compositor works,
  so numbers would not copy over.
- **Grading Blender's raw render values**, Blender's exact chain: a lift would mean something else at every exposure.
- **The margin inside the shape**: nothing spills past the walls, but the mood is full only a margin in; the founder
  chose outside.
- **Trigger zones as volumes**: see above.
- **A volume overriding every field of its effect**: a pocket of mist would reset the crypt's grading around it; each
  volume would repeat what it does not mean to change.
- **One component holding every use** (post-processing, fog, audio): a god object growing with each user, every crate
  depending on every other's fields.
- **Volumes in a section of the scene file, or a resource**: a second way to place things, outside the entity list,
  selection and undo.
- **Fog blended at the reference point**, as post-processing: one mist for the whole screen; the crypt's fog would
  cover the clearing when the camera looks at both.
- **The camera's position as the reference**: an orthographic eye stands 1000 m back along the view; its target is
  where the player looks.
- **Volumetric fog at Low, on a smaller grid**: Low's estimate has the least margin; the closed form keeps the mist.

## Amendment (2026-12-14, issue #224)
A new reason: a measurement. The review of 2026-12-14 found that a spot light's cone in the volumetric fog shimmered
along its edge as the camera moved, in steps a cell wide: the least steady part of the picture. The grid's cells were
aligned with the screen and moved with it over the lights; a cell read each light's cone at one point; and its
history was kept within what the frame found at it and along the view only, so that a cell on the cone's edge, lit
one frame and not the next, dropped its history.

The grid stays what the decision says, a grid of cells over the view, and changes in how it stands and how it is
read:

- **Anchored to the world.** The camera is orthographic: the cells stand at whole numbers of cells from the world's
  origin across the screen and down it, the slices at whole numbers of slices along the view, of a length kept from
  frame to frame (the least of four per doubling spanning what shows). A column and a row more than the screen spans
  cover it wherever it stands. The cells keep their place as the camera pans, as a stable shadow map's texels do. A
  zoom or a turn changes the cells themselves: the grid slides while it lasts, accepted, both being brief.
- **Every light read at four points of a cell**, its distance and its cone as its shadows already were, the points
  moved through the cell from frame to frame in three dimensions, not along the view only.
- **The history kept within what the cells around find**, across the screen and down it too, in a second dispatch
  of the pass, which a fourth texture of cells feeds.

Measured on the light test's spot in both fog volumes, the camera panning: the pixels of the cone's edge varying by
16 levels of 255 or more fall from 1.16 % to 0.28 %, and none varies by 32 any more (0.67 % before). It costs about
0.2 ms of GPU at High at 1080p, 0.1 ms at Medium, and 8 MB at High
([performance.md](../performance.md#volumetric-fogs-steadiness-224-december-2026)).

Rejected:

- **Blending a twentieth of each frame instead of a tenth**: steadier still next to the lamp, but the mist would
  follow a flickering or moving light twice as slowly. Kept for a game's scene to ask for.
- **The eight columns around a cell for the history's bounds**, not the four next to it: 0.07 ms more at High for
  the same steadiness.
- **Anchoring through a zoom**, with cells of a size kept apart from the screen's: the grid would no longer match
  the setting's count of cells, for a movement that lasts a moment.
