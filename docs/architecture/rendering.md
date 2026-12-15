# Rendering architecture

> Crate `fresnel_render`. See also: [ADR 0002 (wgpu)](../decisions/0002-wgpu.md), [ADR 0004 (pre-rendered 2.5D)](../decisions/0004-pre-rendered-2-5d-sprites.md),
> [ADR 0005 (deferred + PBR)](../decisions/0005-deferred-pbr.md), [ADR 0024 (GPU device and surface)](../decisions/0024-gpu-device-surface-and-frame-pacing.md),
> [ADR 0025 (WGSL shaders)](../decisions/0025-wgsl-shaders.md), [ADR 0026 (sprite renderer)](../decisions/0026-sprite-renderer.md),
> [ADR 0029 (GPU pass timings)](../decisions/0029-gpu-pass-timings.md), [ADR 0031 (profiling overlay)](../decisions/0031-profiling-overlay.md),
> [ADR 0039 (animated sprites)](../decisions/0039-animated-sprites.md), [ADR 0042 (G-buffer pass)](../decisions/0042-gbuffer-pass.md),
> [ADR 0043 (deferred lighting)](../decisions/0043-deferred-lighting-and-light-units.md),
> [ADR 0044 (tiled light culling)](../decisions/0044-tiled-light-culling.md),
> [ADR 0045 (tonemapping)](../decisions/0045-tonemapping-and-dithering.md),
> [ADR 0046 (bloom)](../decisions/0046-physically-based-bloom.md),
> [ADR 0047 (anti-aliasing)](../decisions/0047-anti-aliasing.md),
> [ADR 0050 (temporal anti-aliasing)](../decisions/0050-temporal-anti-aliasing.md),
> [ADR 0051 (quality presets)](../decisions/0051-quality-presets.md),
> [ADR 0076 (silhouettes of what shows through)](../decisions/0076-silhouettes-of-what-shows-through.md),
> [ADR 0077 (the editor's grid)](../decisions/0077-editor-grid-drawn-by-the-renderer.md).

## Principle: sprites that behave like 3D

Characters, props and environments are modeled in 3D in Blender, then **rendered to images** from several directions,
**with all their material layers** (see [asset-pipeline.md](../asset-pipeline.md)).
The engine draws these sprites into a **G-buffer**, then computes lighting like a deferred 3D engine.

Consequences:
- thousands of animated entities at minimal cost;
- **per-pixel depth** solves isometric sorting (what is in front of what) and enables real shadows;
- the same pipeline will later accept 3D meshes (greybox primitives, possibly full models).

## Projections

The camera is **orthographic** with a configurable angle: isometric (main projection), top-down, side view.
**The camera angle is a per-project setting** (elevation, and yaw if needed), not an engine constant.
Each game picks its own: e.g. ≈ 30° elevation (2:1 dimetric, the classic "game isometric"), ≈ 35.26° (true isometric),
or steeper for more ground readability. Lower angles show more of characters and walls; higher angles show more ground.
Sprites must be rendered in Blender **at the project's angle**: `fresnel_tools render` reads it from the project
settings (`project.ron`, [asset-pipeline.md](../asset-pipeline.md#project-settings)) and passes it to the Blender
render script ([asset-pipeline.md](../asset-pipeline.md#rendering-sprites-from-blender)), and the game reads it too,
through `Camera::for_project`.
Changing the angle mid-project means re-rendering all assets (automated, but costly in time), so each game should
settle its angle early, ideally by prototyping with greybox primitives.

### Camera

Implemented ([issue #34](https://github.com/PolyFacto/Fresnel/issues/34)). The `Camera` resource is what the window
shows; the renderer uses `Camera::default()` when the world lacks it. A game inserts
`Camera::for_project(&ProjectSettings::load("project.ron")?)`: looking at the origin, at the angle of its project
settings ([ADR 0036](../decisions/0036-project-settings.md)). `Camera::default()` is the default project's camera.

| `Camera` field | Meaning | Default |
|---|---|---|
| `target` | The point of the world at the center of the window, meters | Origin |
| `angle` | `CameraAngle`: `elevation` (0 = side view, π/2 = top-down) and `yaw` (compass heading: 0 faces +Y, π/2 faces +X), radians | `DIMETRIC` |
| `view_height` | The zoom: meters of the world a 16:9 window's height shows, across the view (not along the ground); smaller zooms in | 20 m |

| `CameraAngle` preset | Elevation | Yaw | What it gives |
|---|---|---|---|
| `DIMETRIC` | 30° | 45° | 2:1 dimetric, the classic "game isometric": a ground square looks twice as wide as high |
| `ISOMETRIC` | atan(1/√2) ≈ 35.26° | 45° | True isometric: the three axes look equally long |
| `TOP_DOWN` | 90° | 0° | +X right, +Y up the screen, like a map |
| `SIDE` | 0° | 0° | +X right, +Z up the screen; the ground is seen edge-on |

With a yaw of 45°, the camera faces +X+Y: +X runs up-right on the screen, +Y up-left, and the origin's corner of
a square points at the viewer.

**Smooth motion.** The target shows exactly at the window's center, between pixels if need be: the camera moves
smoothly at any speed, and a sprite it follows stays still on the screen. What stands still in the world falls
between pixels as the camera moves; linear filtering of pre-rendered art makes that a slight, steady softening,
not a shimmer ([ADR 0030](../decisions/0030-smooth-camera-motion.md)).

**Window shape and resolution.** The visible area always contains the 16:9 area `view_height` gives: a 21:9
window shows more on the sides, a 16:10 one (Steam Deck) or 4:3 one more above and below. A game is designed for
the 16:9 area and nobody sees less of it. The same amount of world shows at every resolution: 4K is sharper than
1080p, not wider.

**Screen ↔ world.** `camera.view(viewport)` gives a `CameraView` for a viewport of that many physical pixels (the
window, `WindowState::width()` × `height()`; later an editor panel). Screen positions are physical pixels from the
top-left corner, y going down, as the player's actions give the cursor (`Actions::cursor()`, [input.md](input.md)).

| `CameraView` method | Gives |
|---|---|
| `world_to_screen(point)` | Where a world point shows |
| `screen_ray(pixel)` | The `Ray` (`fresnel_core::math`) into the world under a pixel, along the view |
| `ground_point(pixel)` | The point of the ground (Z = 0) under a pixel: where the cursor aims; `None` in side view |
| `view_projection()` | The world-to-clip matrix the GPU uses |

The view depends on nothing but the camera and the viewport's size, so the editor can drive its own cameras.
Internally the eye stands 1000 m back from the target along the view: what lies within 1000 m of the target,
in front or behind, is drawn. The projection follows wgpu's clip space (depth from 0 to 1, y up).

## G-buffer

Implemented ([issue #76](https://github.com/PolyFacto/Fresnel/issues/76),
[ADR 0042](../decisions/0042-gbuffer-pass.md)). The world's sprites fill the G-buffer, opaque, each pixel at its
own depth; the passes after it read it instead of drawing the world again (`gbuffer.rs`). It follows the window's
size: 25 bytes per pixel, 52 MB at 1080p (the stencil's byte may take 4 where the driver pads it).

| Target | Format | Content | Precision |
|---|---|---|---|
| Albedo | `Rgba8UnormSrgb` | Base color; alpha unused | As packed sprites hold it (BC7 sRGB) |
| Normal and motion | `Rgba16Float` | World-space normal (Z up), octahedral mapping in red and green ([asset-pipeline.md](../asset-pipeline.md#gpu-compression)); in blue and alpha, how far the pixel moved on the screen since the previous frame, in fractions of the screen, y down, for the [temporal anti-aliasing](#temporal-anti-aliasing) | Normal: finer than 10 bits a value. Motion: 11 significant bits |
| ORM | `Rgba8Unorm` | Ambient occlusion (1 = open), roughness, metallic; in alpha, how far what the pixel shows reaches behind it, for the [shadows](#shadows): the square root of its share of 8 m, 0 where it is unknown (plain sprites) | As packed (BC7). Thickness: under a millimeter near none, 2 cm at 1 m, 6 cm at 8 m |
| Emission | `Rg11b10Ufloat` | Emitted light, linear, in candelas per square meter: the layer × the sprite's `emission_nits` | 2 to 3 % of the value |
| Depth and stencil | `Depth32FloatStencil8` | Depth along the view, 0 nearest, 1 where nothing was drawn; in the stencil, what the pixel shows takes [decals](#decals) (1) or refuses them (2), 0 where nothing was drawn | 0.12 mm or better |

Drawing into `Rg11b10Ufloat` needs the GPU feature `RG11B10UFLOAT_RENDERABLE`, and the depth's stencil needs
`DEPTH32FLOAT_STENCIL8`, which every hardware target has: the device requires both, like block-compressed textures
([GPU choice](#gpu-choice)). The passes reading the depth read it through a view of the depth alone.

- **Per-pixel depth.** A sprite's quad faces the camera at its anchor's depth. A packed sprite adds, at each
  pixel, the offset its depth layer holds: `mix(depth_range_m.0, depth_range_m.1, depth)` meters along the view.
  The depth test keeps the nearest pixel: a character walking through a pillar is cut by it pixel by pixel, and a
  prop stands on a floor whatever its anchor.
- **Coverage.** A pixel shows where the albedo's alpha, sampled between texels, is at least one half, and nothing
  shows elsewhere: edges are hard. Translucency waits for the forward pass.
- **Plain sprites** (`Sprite`, from a PNG or made in code) have the **default material**: their texture as base
  color, the normal facing the camera, flat at their anchor's depth, ambient occlusion 1, roughness 1 (matte),
  metallic 0, and their tinted colors as emission, as bright as `Sprite::emission_nits` (0 by default: none).
- **Packed sprites** bring every layer of their page: normals, depth, back depth, ORM and emission, sampled at the
  same place. The back depth, less the depth, gives the thickness the ORM target's alpha holds.
- **Motion.** Every sprite writes how far its pixels moved on the screen since the previous frame: the camera's
  motion (the view holds the previous frame's matrix) and the sprite's own, the distance it moves over a tick times
  the ticks since the previous frame (`SpriteInstance::motion`). The camera is orthographic: a depth offset along
  the view does not move a pixel on the screen, so the quad's motion is every pixel's. The motion had no room of its
  own: the four color targets already cost the 32 bytes a pixel every GPU draws into at once
  (`max_color_attachment_bytes_per_sample`), so it shares the normal's target, widened to half floats (4 more bytes
  a pixel, the cost a target of its own would have had).

## Lighting

Implemented ([issue #77](https://github.com/PolyFacto/Fresnel/issues/77),
[ADR 0043](../decisions/0043-deferred-lighting-and-light-units.md); culling:
[issue #78](https://github.com/PolyFacto/Fresnel/issues/78), [ADR 0044](../decisions/0044-tiled-light-culling.md);
spot lights: [issue #182](https://github.com/PolyFacto/Fresnel/issues/182); area lights:
[issue #183](https://github.com/PolyFacto/Fresnel/issues/183), [ADR 0079](../decisions/0079-spot-and-area-lights.md)).
The world's lights light the G-buffer,
physically based: each sprite's base color, normals, roughness and metallic decide how it scatters and reflects
them, its ambient occlusion how much of the surroundings it sees. Lights are in **physical units**, and the
**exposure** sets how bright the world shows.

```rust
// A night in the hall: a pale moon, a dark blue sky, a torch.
world.spawn((
    DirectionalLight { color: Color::new(0.6, 0.7, 1.0), illuminance_lux: 1.0, ..DirectionalLight::default() },
    AmbientLight::new(Color::new(0.3, 0.4, 0.7), Color::new(0.2, 0.2, 0.2), 1.5),
));
let torch = PointLight::new(Color::new(1.0, 0.6, 0.3), 800.0, 8.0).with_shadows();
world.spawn((Position::new(Vec3::new(2.0, 1.0, 1.5)), torch));
// A lamp over the door, 3 m up, shining down in a cone of 60°.
let lamp = SpotLight::new(Color::new(1.0, 0.8, 0.6), 1_500.0, 6.0).with_cone(60_f32.to_radians(), 0.3);
world.spawn((Position::new(Vec3::new(0.0, 4.0, 3.0)), lamp));
// A window of 1 × 1.5 m in the west wall, its moonlight towards +X.
let window = AreaLight::new(Color::new(0.6, 0.7, 1.0), 400.0, 8.0, 1.0, 1.5).aimed(90_f32.to_radians(), 0.0);
world.spawn((Position::new(Vec3::new(-3.0, 2.0, 1.2)), window));
// The exposure: the scene's global volume (Post-processing).
world.spawn((Volume::new(VolumeShape::Everywhere), PostProcess::with_exposure(1.5)));
```

| Component | Fields | Meaning |
|---|---|---|
| `PointLight` | `color`, `intensity_lm`, `range_m` | A light at its entity's `Position`, moving smoothly between ticks; luminous power in lumens (a candle 12, a 60 W bulb 800, a 100 W one 1,500); lights nothing beyond its range, fading out smoothly before. `casts_shadows` (`with_shadows()`), off by default: whether it casts [shadows](#shadows), wherever it is among the lights bringing the most light to a place |
| `SpotLight` | `color`, `intensity_lm`, `range_m`, `cone_angle`, `cone_blend`, `aim_heading`, `aim_elevation`, `casts_shadows` | A light at its entity's `Position` shining into a cone: a point light of the same lumens, range and shadows whose cone masks its light, as Blender's spot (ADR 0079). Along its axis, a spot of 800 lm lights as a bare bulb of 800 lm, and narrowing the cone darkens nothing inside it: its lumens are the bulb's, not the light it lets out. `cone_angle`, the cone's full angle in radians, up to π (Blender's *Spot Size*, 45° by default); `cone_blend`, from 0 (a hard edge) to 1 (Blender's *Blend*, 0.15 by default): the edge is `smoothstep((cos θ − cos(cone_angle / 2)) / ((1 − cos(cone_angle / 2)) · cone_blend))`, θ the angle from the axis. `aim_heading` and `aim_elevation`, the way it shines, in radians, as the sun's (−π/2 straight down, by default); `aim()` gives the unit vector, `cone_mask(direction)` what the cone lets out that way. `with_cone()`, `aimed()`, `with_shadows()`. Its aim is not interpolated between ticks |
| `AreaLight` | `color`, `intensity_lm`, `range_m`, `width_m`, `height_m`, `aim_heading`, `aim_elevation`, `casts_shadows` | A rectangle lit on one side, centered on its entity's `Position`: a window, a neon strip, a glowing panel, as Blender's area light with *Normalize* on (ADR 0079). `intensity_lm` is what the whole rectangle sends out: its luminance is Φ / (π · `width_m` · `height_m`), `luminance_nits()`, so that enlarging it spreads the same light, and the sprite drawing it can glow as bright (`emission_nits`). Its width stays horizontal, along `right()`, the right of its aim's heading: a window in a wall stands upright, a panel facing down turns with its heading. `aim_heading` and `aim_elevation`, the way its lit side faces, as a spot's (straight down by default); `aim()` gives the unit vector. Its range is measured from the rectangle's nearest point, faded as a point light's; its shadows are cast from its center. Soft light, and on polished surfaces the long highlight of its shape; three times a point light's cost per pixel ([performance.md](../performance.md#area-lights-183-december-2026)). `aimed()`, `with_shadows()` |
| `DirectionalLight` | `color`, `illuminance_lux`, `heading`, `elevation` | The sun or the moon: illuminance of a surface facing it, in lux (noon sun 100,000, sunset 400, full moon 0.3); where it stands, in radians, heading like the camera's yaw (0 towards +Y, π/2 towards +X), elevation above the horizon. `direction()` gives the unit vector towards it. It casts [shadows](#shadows) wherever it is among the lights bringing the most light to a place, as the point lights do |
| `AmbientLight` | `sky`, `ground`, `illuminance_lux`, each optional | Light from all around: a surface facing up receives `illuminance_lux` of the sky's color, one facing down of the ground's, one facing sideways half of each; darkened by the sprites' ambient occlusion. The scene's on an entity without a `Volume`, a place's own next to one ([The ambient light by place](#the-ambient-light-by-place)). `AmbientLight::new(sky, ground, illuminance_lux)` names the three |

| Setting | Meaning | Default |
|---|---|---|
| `PostProcess`'s `exposure_ev100`, a volume's ([Post-processing](#post-processing)) | The exposure value at ISO 100: each step up halves the brightness shown. About 15 for a sunny day, 7 for a lit room, 2 for a street at night. The renderer reads the frame's, `FramePostProcess::exposure()`, blended from the volumes at the camera's target | 0: 1.2 cd/m² gives 1, the light buffer's white, which the tonemapper shows light grey (0.18 cd/m² gives middle grey, shown as it is) |
| `Tonemapping` (resource) | How the exposed light reaches the screen ([Output](#output)): `AgX` or `AcesFilmic` | `AgX` |
| `Reflections` (resource) | How far a reflection's ray goes ([Reflections](#reflections)): `reach_m`; how much is laid and up to which roughness are a volume's `reflection_intensity` and `reflection_max_roughness` | 12 m |
| `Bloom` (resource) | How far bright light glows around itself ([Bloom](#bloom)): `levels`; how much is a volume's `bloom_intensity` | 6 levels |
| `Shadows` | How shadows look ([Shadows](#shadows)): `thickness_m`, how far behind their front plain sprites reach; `sun_reach_m`, how long the directional light's shadows may be. What they cost is `RenderQuality::shadows` | 0.5 m, 6 m |
| `RenderQuality` | The player's settings ([Quality presets](#quality-presets)); for the lights, `light_culling` (a `LightCulling`): `max_lights`, point, spot and area lights in view lighting the frame, at most; `max_lights_per_tile`, lights a tile of the screen lists, at most, what a pixel pays for in the worst case; `is_enabled`, off, every pixel reads every light, the same picture, slower ([Light culling](#light-culling)). `shadows` (an `Option<ShadowQuality>`, `None` off): `resolution` (`Half`, `Full`), `steps`, `max_lights` (1 to 4) ([Shadows](#shadows)) | High: 4,096 lights, 256 per tile, enabled; shadows at half resolution, 16 steps, 4 lights |

- **One directional light and one ambient light of the scene** (an `AmbientLight` without a `Volume`) are used:
  those of the entity of the smallest index, with a warning (every 5 s) if there are several. Without a directional
  light, there is none (a night inside). Without an ambient light, and for the fields the scene's does not name,
  the engine's default, `BlendedAmbientLight::default()`: white all around, as bright as shows matte base colors as
  they are at the default exposure. A world without lights therefore looks as the sprites were drawn, through the
  tonemapper: middle tones as they are, light ones a little darker. `AmbientLight::neutral(exposure)` is the same
  light for another exposure, every field named: the editor shows a prefab under it
  ([editor.md](../editor.md#editing-a-prefab)).
- **Each place may have its own ambient light**, carried by a volume
  ([The ambient light by place](#the-ambient-light-by-place)).
- **Point, spot and area lights**: thousands; each pixel pays only for those reaching what its tile of the screen shows
  ([Light culling](#light-culling)). Beyond the limits of the quality's `LightCulling`, the **brightest** are kept
  (the most lumens, whatever their kind, then the entity of the smallest index), with a warning every 5 s. Lights
  out of view cost nothing and never count.
- **Emission**: an animated sprite's emission layer gives the color; `AnimatedSprite::emission_nits` its
  brightness, the luminance of the layer's white (100 cd/m² by default, a glow for torch-lit scenes; thousands to
  show in daylight). A plain sprite emits its own tinted colors, as bright as `Sprite::emission_nits`: markers made
  in code that must read in the dark, such as the mini golf demo's ball and aim. Emission lights nothing around it:
  give a fire a `PointLight`.
- **Scene files** write the lights ([scenes.md](scenes.md#the-engines-components)).

The presentation system `render.lights` (stage `render.prepare`, after `render.sprites`) gathers them each frame:
point, spot and area lights at their interpolated position, in **one list** sorted by luminous power (the
brightest first, then by entity, then the point light, the spot and the area light of the same entity in that
order), and the directional light in use; `render.ambient` gathers the ambient lights
([The ambient light by place](#the-ambient-light-by-place)). The renderer keeps the lights the camera may show (their bounding sphere against the view's box), as
many as `max_lights`, in that order.

Every light reaches the GPU in **three records**, at the same index of three buffers, whatever its kind: its
bounding sphere (16 bytes), which only the culling reads; what the lighting reads of every light (32 bytes:
position and range; intensity in candelas; its kind and shadow slot); its shape (32 bytes: a spot's axis, the
cosine of its cone's half angle and one over its edge's width; an area light's half width and half height, vectors
from its center), which the lighting reads for spots and area lights only, and the culling for area lights. The
lighting adds them in their order and branches by kind. One 64-byte record for all, as ADR 0079 first had it, slowed
point lights down measurably (the culling by 70 %, [performance.md](../performance.md#spot-lights-182-december-2026)),
and so did one 32-byte record for all pointing to a spot's shape (the culling, branching to find the sphere, by 10 to
25 %): split, a point light costs what it cost before spots. The list sorts small keys (the rank and the index), not
its entries, which kept gathering the lights as fast as before.

### Light culling

Before the lighting, a compute pass (`light_culling_pass.rs`, `shaders/light_culling.wgsl`) lists for each tile of
**32×32 pixels** the lights reaching what it shows (and, while the [volumetric fog](#volumetric-fog) is on, for each
column of its cells, the same way):

1. A workgroup of 16×16 invocations per tile takes the tile's nearest and farthest depths from the G-buffer
   (each invocation reads 4 pixels). A tile showing nothing lists nothing.
2. The camera being orthographic, what the tile shows between these depths is a box aligned with the view: a
   light reaches the tile when its bounding sphere (plus 1 mm against rounding) touches the box: a point light's
   range around it; a spot's, the smallest sphere holding its cone cut at its range (for a half angle *a* above
   45°, centered *r* cos *a* along its axis, of radius *r* sin *a*; otherwise centered and of radius *r* / (2 cos
   *a*)), so that a narrow spot lists itself in far fewer tiles than a point light of its range; an area light's,
   its range plus half its diagonal around its center. The test of the sphere is exact. An area light's sphere
   reaches the culling with a negative radius: the culling then reads its shape and leaves out the tiles whose box
   lies wholly behind its lit side.
3. Every light in view is tested, 256 at a time (one per invocation); those touching the tile are listed **in
   their order**, the brightest first, up to `max_lights_per_tile`.

The lighting then adds, for each pixel, its tile's lights in that order: **the picture is identical, bit for bit,
to every light at every pixel** (`RenderQuality`'s `light_culling.is_enabled` off). Beyond `max_lights_per_tile`, a tile lists its
brightest; the culling counts the tiles that overflowed and the most lights touching a tile, which come back to the
CPU a few frames later, without waiting (`readback.rs`, shared with the GPU timings): counters, and a warning every
5 s.

| Buffer | Content | Size |
|---|---|---|
| Lights | The point, spot and area lights in view, the brightest first, in three buffers: bounding spheres (culling); position, range, intensity in candelas, kind and shadow slot (lighting); shapes, a spot's cone or an area light's sides (lighting, spots and area lights; culling, area lights) | 16 + 32 + 32 bytes a light, `max_lights`: 320 KB for 4,096 |
| Tiles' lists | For each tile, row by row: how many lights touch it (more than it lists when it overflows), then the indices of those it lists | 4 bytes × (`max_lights_per_tile` + 1) a tile: 2 MB at 1080p, 8 MB at 4K for 256; made again with the window's size and when the limits change |

Tiles over a silhouette (a pillar's edge before the floor far behind) have deep boxes and list the most lights:
they are the first to overflow. Cost: [performance.md](../performance.md#tiled-light-culling-78-december-2026).

### Lighting pass

One triangle covering the screen (`lighting_pass.rs`, `shaders/lighting.wgsl`), for each pixel where a sprite was
drawn:

1. The **position** in the world is rebuilt from the depth, through the inverse view-projection; the **normal**
   unfolded from the octahedral mapping.
2. **Material**: metallic and roughness. Non-metals scatter their base color (Lambert) and reflect 4 % facing the
   viewer; metals reflect their base color and scatter nothing. Specular reflection: GGX, height-correlated Smith
   visibility, Schlick's Fresnel; roughness at least 0.045.
3. **Ambient light**, that of the pixel's place ([below](#the-ambient-light-by-place)): the hemisphere of sky and
   ground, scattered according to the normal, and reflected along the
   reflected direction (a sharp horizon on polished surfaces, blurred on rough ones, weighted by Karis's fit of
   the environment's reflection), so that metal never goes black; both times the ambient occlusion. Where the
   [screen-space reflections](#reflections) found what the surface mirrors, their light stands for the reflected
   one, by how far it can be trusted.
4. The **directional light**, then **the lights its tile lists** ([Light culling](#light-culling)): inverse square
   of the distance, faded to nothing at the range (`(1 − (d/r)⁴)²`), never closer than 1 cm; a spot's times its
   cone's edge, a pixel outside the cone going no further; an **area light** as described below, faded from the
   rectangle's nearest point; each times how much of it reaches the pixel ([Shadows](#shadows)).
5. Plus the **emission**; then veiled by the [height fog](#height-fog) of the volumes where the pixel lies; times the
   **exposure** (`1 / (1.2 × 2^ev100)`), into the light buffer.

Where nothing was drawn, the light buffer holds the `ClearColor`, as it is: not lit, not exposed, not fogged (the
output tonemaps it with the rest).

**Area lights** (`shaders/area_light.wgsl`, ADR 0079). A pixel behind the rectangle's lit side, or beyond its range
from the rectangle's nearest point, gets nothing. Otherwise the rectangle's four corners, seen from the pixel, are
taken into its tangent frame (X towards the view along the surface, Z the normal):

- the **diffuse** light is the rectangle's exact form factor: the share of a cosine lobe it covers, clipped to the
  horizon, integrated edge by edge in closed form (`atan2` of each edge's sine and cosine);
- the **reflection** uses **linearly transformed cosines** (Heitz, Dupuy, Hill and Neubelt, 2016): the corners
  turned by the inverse of the matrix that shapes a cosine lobe into the BRDF's reflection for this roughness and
  angle of view, then the same form factor; times the reflection's magnitude, `F₀ (m − f) + f` keeping Schlick's
  Fresnel (*m* the reflection's albedo, *f* the part Fresnel's rise weighs);
- both times the luminance, `intensity_cd` (Φ / π, along its normal) over its area.

The matrix and the magnitudes come from **two tables of 64 × 64 cells** (rows by roughness, columns by
√(1 − cos θ) of the view), filtered between cells by the GPU: `ltc/matrix.bin` (`Rgba16Float`, each inverse matrix
divided by its middle value, four values left) and `ltc/amplitude.bin` (`Rg16Float`), 48 KB embedded in the engine.
They are **ours**, fitted to the lighting's own BRDF (GGX, height-correlated Smith, the same 0.045 least roughness),
written from the paper: `fresnel_tools ltc-fit crates/fresnel_render/src/ltc` fits each cell by a simplex search
(the error cubed over both densities, sampled from both, Heitz et al.'s measure), a row of roughness per job, in
6 s on the 16 threads of the reference machine (65 s on one core). **Fit them again whenever the BRDF changes**:
`fresnel_tools`' test `ltc::accuracy` reads the committed tables as the GPU does (half floats, filtered) and checks a
1 × 0.5 m panel's reflection over a floor seen from 30° against the exact integral, at roughnesses 0.1, 0.35 and
0.6: 0.23 %, 3.1 % and 10.5 % of relative RMS error, half floats included (ADR 0079's prototype: 0.2, 3.2 and
10.5 %); it also checks the clipped form factor against an exact integral.

The lighting shader has **two entry points**, compiled into two pipelines: `fragment_main` without the area lights'
code, `fragment_main_with_area_lights` with it, which the renderer takes for the frames with an area light in view.
That code, even never run, slowed point lights down by 15 to 40 % ([performance.md](../performance.md#area-lights-183-december-2026)).

| Target | Format | Content |
|---|---|---|
| Light buffer | `Rg11b10Ufloat` | The lit image, linear, times the exposure: 1 is white, above is brighter (HDR). 2 to 3 % of each value; 4 bytes per pixel, made again with the G-buffer at each window size |

### The ambient light by place

A crypt is lit by its own darkness and its brass reflects it; the courtyard beside it is lit by the sky
([ADR 0084](../decisions/0084-reflections.md), [issue #194](https://github.com/PolyFacto/Fresnel/issues/194)). An
`AmbientLight` next to a `Volume` on the same entity is **that place's**: where the volume stands, it changes the
fields it names (the sky's color, the ground's, the illuminance), from the scene's ambient light or from the volumes
applying before it, by its weight there, as every [volume](volumes.md#what-volumes-carry) blends what it carries.

```rust
// The scene's: dusk.
world.spawn((AmbientLight::new(Color::new(0.6, 0.7, 1.0), Color::new(0.35, 0.3, 0.25), 20.0),));
// The crypt's: twenty times darker under the same colors, fading in over a meter around it.
world.spawn((
    Position::new(Vec3::new(15.0, 6.0, 1.5)),
    Volume { margin_m: 1.0, ..Volume::new(VolumeShape::Box { size_m: Vec3::new(6.0, 4.0, 3.0), heading: 0.5 }) },
    AmbientLight { illuminance_lux: Some(1.0), ..AmbientLight::default() },
));
```

- **Blended per pixel, from the pixel's place**, on the GPU, as the [fog](#height-fog) is, not at the camera's
  target: a doorway between the crypt and the courtyard shows both ambient lights, each on its side, and what stands
  in a volume's margin takes some of each. The presentation system `render.ambient` gathers the scene's light, then
  the volumes carrying one, in the order they apply; the renderer copies those the camera may show into a uniform
  buffer (their shapes, margins, the fields they name), at most **32**; the scene's light, and a volume standing
  everywhere under every other, are blended once into what every pixel starts from, so that a scene without places
  pays no volume. Beyond 32, those of the
  lowest priorities are left out, with a warning every 5 s; the profiling overlay counts them
  (`render.ambient_volumes`). The shapes, their distances and the fade are the fog's
  (`shaders/volume_shape.wgsl`, shared), and the blend is `fresnel_volumes`': a test runs the shader at points all
  around volumes of every shape and compares with the Rust.
- **The scene's light applies first**, everywhere, whatever the volumes' priorities; each field is blended on its
  own, then the colors are given the illuminance.
- **What reads it**: the lighting's ambient term, both what a surface scatters and what it reflects where the
  [screen-space reflections](#reflections) found nothing, so a place's metal shows that place's sky and ground; the
  [height fog](#height-fog)'s mist, lit by the ambient light of the pixel's place; the
  [volumetric fog](#volumetric-fog), each cell by the ambient light of its own place, the mist above the grid by that
  of the grid's top.
- **Every preset has it**: it is how places are lit, not an effect. Its cost is in
  [performance.md](../performance.md#the-ambient-light-by-place-194-december-2026).
- **Scenes, scripts, the editor**: `AmbientLight: (illuminance_lux: 1.0)` in a scene file, the fields named only
  ([scenes.md](scenes.md)); `AmbientLight[crypt].illuminance_lux = 0.5` from a script, nil where unset
  ([scripting.md](scripting.md#components)); the inspector's boxes, each field starting from the engine's default
  ([editor.md](../editor.md#volumes-and-decals)), the view showing the light as it is edited.

What it leaves out, by design:

- **A volume is no wall**: light does not stop at a crypt's door, it fades across the volume's margin. A volume
  without a margin cuts the ambient light along its faces, on the floor as on the walls.
- **A reflection found on the screen shows what stands there, lit by its own place**; only where the rays found
  nothing does a surface reflect its own place's sky and ground, which is not what stands beyond a doorway.
- **No environment maps**: a place's reflection off the screen is a sky and a ground of two colors
  ([ADR 0084](../decisions/0084-reflections.md)).

### Height fog

Implemented ([issue #197](https://github.com/PolyFacto/Fresnel/issues/197),
[ADR 0080](../decisions/0080-volumes-and-post-processing.md#fog)). Mist by place: what lies low sinks into it, thick
at the bottom of a pit, none in the clearing next to it. A component, **`Fog`**, next to a [`Volume`](volumes.md), every
field optional, as `PostProcess`'s:

```rust
// A pit's mist, lying under 30 cm, faded in over a meter around the pit; seen from the clearing, it shows.
world.spawn((
    Position::new(Vec3::new(15.0, 6.0, -1.0)),
    Volume { margin_m: 1.0, priority: 1, ..Volume::new(VolumeShape::Cylinder { radius_m: 3.0, height_m: 3.0 }) },
    Fog { density: Some(0.6), height_m: Some(-0.7), falloff_m: Some(0.35), ..Fog::default() },
));
```

| `Fog` field | Meaning | Default |
|---|---|---|
| `density` | The light a meter of mist takes out at `height_m`, per meter: 0.1 lets 90 % through a meter | 0: no mist |
| `height_m` | The height `density` is given at, in the world's meters (not above the volume's position) | 0 |
| `falloff_m` | Meters over which the density grows e-fold (2.7 times) below `height_m` and falls as much above it: 0.3 for mist lying flat, 3 for a haze thinning slowly upwards. At least 1 cm is used | 1 |
| `color` | The mist's albedo: the share of each color of the light it takes out that it scatters back (Blender's *Principled Volume* *Color*); white for water droplets, darker for smoke | White |
| `height_variation_m` | How far `height_m` rises and sinks over the ground, by a noise ([Fog noise](#fog-noise)): the mist's surface rolls | 0: flat |
| `density_variation` | How much `density` grows and thins, by a noise in 3D, as a share of it: 0.5 from half as dense to half as dense again, 1 from clear patches to twice as dense | 0: even |
| `swirl_size_m` | The size of the noise's largest patches, in meters, with others half and a quarter as large through them | 2 |

**Blended where each point lies, on the GPU**, unlike `PostProcess`: a pit's mist must show from the clearing, not
only when the camera's target stands in it. Each frame, the presentation's `render.fog` gathers the volumes carrying
`Fog` at their interpolated position, in the order they apply (`FogVolumes`); the renderer keeps those the camera may
show (their shape's bounding sphere grown by their margin, against the view's box; global volumes always) and copies
their shape, margin, position and named fields to a uniform buffer (`gpu_fog.rs`). **32 at most**
(`MAX_FOG_VOLUMES`); beyond, those of the lowest priorities are left out, those the others cover, with a warning every
5 s; the profiling overlay counts them (`render.fog_volumes`). Each pixel then blends them as `fresnel_volumes` blends
volumes at the reference point: each field from the engine's default (`BlendedFog::DEFAULT`), moved by each volume
naming it towards its value by its weight at the pixel, in the order they apply.

**The density field** is one WGSL file, `shaders/fog_density.wgsl`, which the [volumetric fog](#volumetric-fog)
reuses: the shapes' distances and the smoothstep across
the margin, the blending (`fog_at`), and the density at a height (`fog_density`: `density × exp(−(z − height_m) /
falloff_m)`, its exponent capped at 80 so that it never overflows, 0 without mist). **Tested against the Rust**: a
compute shader blends a global haze, a turned box, a cylinder and a nested sphere, each naming some fields, at
3,971 points inside, across and beyond their margins, on the GPU; the values match `Volume::weight` and
`Fog::blend_into` within 10⁻⁴ (`gpu_fog/shader_check.rs`). The test runs on the machine's GPU, or a software one:
lavapipe on the Linux CI (`mesa-vulkan-drivers`), WARP on Windows'; it fails, never skips, without one.

**In the lighting pass**, no pass added, after the lights and the emission: the camera being orthographic, the optical
depth of the mist from far above down to the pixel, along the view, has a closed form from the fog's values at the
pixel, `τ = density × falloff / sin(elevation) × exp(−(z − height) / falloff)`, and the light reaching the camera is
`surface × T + mist × (1 − T)`, `T = e^−τ`. The mist sends the ambient light it scatters, that of the pixel's place
([The ambient light by place](#the-ambient-light-by-place)): its color times the mean
radiance of the sky and the ground, `(E_sky + E_ground) / 2π`. It depends on the pixel's height and the camera's
elevation only: the mist stays still as the view pans. **No distance fog**: every point is equally far from an
orthographic eye. **The background** (`ClearColor`) shows unfogged: it is no place in the world, and a game wanting
a world drowned in mist sets its clear color to the mist's. Without fog volumes in view, the pixel skips it all.

What the closed form leaves out, by design, at Low, where it stands in for the [volumetric fog](#volumetric-fog):

- **The fog is read where the surface lies**, and taken as reaching up forever: a surface just outside a pit's
  margin shows no mist, even where the view crosses the pit's mist in front of it; one inside shows the pit's mist
  as if it went on above the pit. Margins soften both.
- **The mist dims no light**: neither the light reaching the surfaces in it, nor the ambient light reaching its own
  depths. Thick mist shows brighter than Cycles' ([Light test](#light-test)); give a dense mist a darker color.
- **Only the ambient light lights the mist**: no shafts, no glow around torches but the bloom's.

Scenes save it as any component (`Fog: (density: 0.4, height_m: 0.3)`, [scenes.md](scenes.md)); scripts read and
write it ([scripting.md](scripting.md)); the editor's fields come with
[#189](https://github.com/PolyFacto/Fresnel/issues/189). Every preset keeps the mist: Low in this closed form, the
others through the volumetric fog. Cost: [performance.md](../performance.md#height-fog-197-december-2026).

#### Fog noise

Implemented ([issue #220](https://github.com/PolyFacto/Fresnel/issues/220),
[ADR 0082](../decisions/0082-fog-noise.md)). A still noise breaks the mist up: its surface rises and sinks by up to
`height_variation_m`, its density grows and thins by up to `density_variation` of itself, in swirls of
`swirl_size_m`. Blended by place, like the other fields: a crypt's mist can roll while the clearing's haze stays even.

```rust
// A pit's mist, its surface rolling by up to 15 cm, from clear patches to twice as thick, in swirls of a meter.
Fog { density: Some(0.6), height_m: Some(0.1), falloff_m: Some(0.35), height_variation_m: Some(0.15),
      density_variation: Some(0.8), swirl_size_m: Some(1.0), ..Fog::default() }
```

- **Where it applies**: `fog_at` (`shaders/fog_density.wgsl`) blends the fields (`fog_blend_at`), then moves the
  height by a noise over the ground (`fog_height_noise`, the same at any height) and the density by a noise in 3D
  (`fog_density_noise`), each only where its variation is not 0. Both kinds of fog read it. The volumetric fog's cells
  sample it, so the mist billows in the air, lit by the lights. **At Low, the closed form reads it where the surface
  lies**: the height rolls as anywhere, but the density shows as patches on the ground, not billows.
- **The noise**: Perlin's gradient noise in 3D, as Blender's *Noise Texture*, three octaves (the swirls, then half and
  a quarter as large, each half as strong), normalized as Blender's, times a contrast of 2.5 (`SWIRL_CONTRAST`),
  within −1 and 1. A variation of 1 leaves clear patches at about one point in a hundred.
- **Read from a texture**, made once at startup on the CPU (`fog_noise.rs`, 10 ms in a release build): 64³ signed
  bytes, 8 cells of the lattice across, repeated across space by its sampler. Each octave is one filtered lookup,
  turned about the vertical by the golden angle and shifted for each power of two, so that the octaves never repeat
  together. Computing the noise in the shader instead cost the lighting at Low nine times more (ADR 0082).
- **The swirls' size, never stretched**: the octaves are read at whole powers of two only, the same lookup for the
  same size everywhere. The size selects four of them, the largest fading in and the smallest fading out as it grows
  from one power to the next. Across a margin between two sizes the swirls change size and are never stretched;
  normalized by the root of the strengths' squares, the noise varies as much at any size.
- **Smooth**: no flicker under the temporal anti-aliasing or the grid's reprojection, for swirls larger than a few of
  the grid's cells. The editor takes them from 25 cm.
- **Tested on the GPU** (`gpu_fog/shader_check.rs`): within −1 and 1, a mean near 0, a deviation within 25 % at sizes
  from 1 to 4 m; a roughness that changes by under 10 % once scaled by the size, i.e. never stretched; continuous
  across a whole power of two; the height's noise the same at any height and unrelated to the density's; the fields
  moved within their variations, an even fog untouched. The texture's noise is tested in Rust: zero at the lattice's
  points, tiling without a seam, smooth across its cells.

Cost: [performance.md](../performance.md#fog-noise-220-december-2026).

### Volumetric fog

Implemented ([issue #198](https://github.com/PolyFacto/Fresnel/issues/198),
[ADR 0080](../decisions/0080-volumes-and-post-processing.md#fog)). From Medium up, the mist of the `Fog` volumes is
lit by every light, kept off where the shadow maps say they are hidden: torches glow in it, a spot's cone shows, a
low sun's shafts pass between pillars with their shadows. Nothing to set: the same `Fog` volumes, the same lights;
the player's `RenderQuality::volumetric_fog` says what it may cost.

**A grid of cells over the view** (`shaders/fog_grid.wgsl`): columns across the screen, rows down it, slices along
the view, every slice as long. It spans the depths the frame shows, from the nearest less 2 m (`FOG_HEADROOM_M`: the
mist just above the tallest thing in view) to the farthest, at least 1 m: the light culling's tiles find both as they
read the depth (atomics into an 8-byte buffer), so that the slices are spent where the scene is, whatever the zoom.
Above the grid, the mist reaches up as the height fog's closed form, lit by the ambient light and the directional
light, which nothing shadows there.

**Anchored to the world** ([issue #224](https://github.com/PolyFacto/Fresnel/issues/224)), as a stable shadow map is
to its texels: the camera being orthographic, the cells stand at whole numbers of cells from the world's origin
across the screen and down it, the slices at whole numbers of slices along the view. A cell lights the same place as
the camera pans, and finds its history in one cell of the previous frame's grid: nothing slides over the lights.
What it takes:

- **One column and one row more** than the setting's (161 × 91 at High), so that the cells cover the screen wherever
  it stands over them. Each frame, the CPU finds where the screen's top-left corner stands in its cell
  (`FogGrid::origin`, `grid_origin` in `volumetric_fog_pass.rs`); the shaders go from the grid to the screen and
  back through it (`fog_screen_position`, `fog_grid_position`), without the temporal anti-aliasing's jitter, which
  would move the cells within a pixel.
- **Slices of a length kept from frame to frame**: the least of four lengths per doubling
  (`FOG_SLICE_LENGTHS_PER_OCTAVE`) that spans what the frame shows with one slice to spare, the spare one spent on
  starting at a whole number of slices from the world's origin (`anchored_fog_span` in `light_culling.wgsl`). Up
  to a fifth of the slices lie beyond what shows. The light culling, which finds the depths the frame shows, writes
  the span once, for the passes after it (`FogSpan`): each finding it again could round it a slice apart.
- **A zoom or a turn of the camera** changes the cells themselves: the grid then slides for as long as it lasts, as
  it does when what the frame shows changes enough for the slices' length to change.

**Lighting the cells**, after the light culling and the shadow maps, in one compute pass, a workgroup per column
(`volumetric_fog_pass.rs`, `shaders/volumetric_fog.wgsl`). Each cell reads the fog's values (`fog_at`) at a point of
it, its optical depth over its stretch of the column's middle line in closed form (the height's exponential is
integrated exactly), and the light reaching it from all around, `L`: the ambient light's, the mean radiance of the
sky and the ground; the directional light's illuminance; each light its column lists, a point or spot light's
intensity over the distance squared (at least half the cell's largest side, so that a cell holding the light gets
about its mean over the cell, not the infinite light at its center), an area light's luminance times the solid
angle its rectangle covers (two triangles, Van Oosterom and Strackee), faded from its nearest point as the lighting
fades it. Each light is kept off by the **shadow maps** of its slot ([Shadows](#shadows)), as strongly as the
shadows' setting. **The lights are read at four points of the cell** (`SAMPLE_SPREAD`: one per row and per column
of a 4 × 4 grid across it, and per quarter of its slice, all moved by the frame's jitter), their distance, their
cone and their shadows alike: the cell gets the share of it each light reaches, and the edge of a spot's cone or of
a shadow in the mist fades across a cell. Read at one point, a shadow's edge stepped from a column of cells to the
next, and the steps slid across the scene as the camera followed the player (#198's demo); so did a spot's cone,
whose mask was still read at one point (#224). The mist scatters evenly (Blender's *Principled Volume*, its
anisotropy 0): a cell holds `color × L / 4π`, exposed, and its mean extinction per meter, in half floats.

**Its lights**: the light culling lists each column's lights as it lists the tiles' (a second entry point,
`cull_fog_columns`, the same test of the lights' bounding spheres against the column's box over the whole grid), up
to `max_lights_per_tile`, the brightest first; overflow is counted (`render.fog_columns_full`,
`render.lights_per_fog_column_max`) and warned about every 5 s, as the tiles'.

**Steady**: each frame moves the cells' sample points within them, across, down and along the view, by the steps of
Roberts' sequence in three dimensions (an even spread through the cell over any run of frames), and a second
dispatch of the pass (`shaders/volumetric_fog_blend.wgsl`) blends each cell with what the previous frames held where
it stood (its middle reprojected through the previous view into the previous frame's grid: the same cell while the
camera pans): a tenth of the new, the rest the history's, the history first **kept within what this frame finds at
the cell and around it**: the cells next to it across the screen and down it, and theirs and its own along the view.
The jitter averages out, with no flicker under the temporal anti-aliasing, and a moving light leaves no trail: where
it was, this frame finds no light, and the history cannot keep it. Around the cell and not along the view alone
(#224): on the edge of a spot's cone, a cell lit one frame and not the next dropped its history every other frame.
The cells hold exposed light; the history is brought to the frame's exposure when it changes. A grid made again, or
switched on, starts from the frame's own cells. Measured:
[performance.md](../performance.md#volumetric-fogs-steadiness-224-december-2026). What stays the least steady is the
air within a cell or two of a point or spot light, where its light changes the most across a cell.

**Towards the camera**: the same dispatch's first invocation of each column adds the slices up front to back, storing at each slice's near
end the light the slices before it send and how much of what lies behind them shows through: each slice dims what
lies behind by `T = e^−(extinction × length)` and adds its light times `1 − T`. **The lighting pass reads it** in
place of the closed form, filtered across the columns and along the view: the mist above the grid, then the grid
read a little in front of the surface, then the mist from that point down to the surface, in closed form with the
fog's values at the surface, **lit as the surface is**: each light the pixel adds up brings the air there its
illuminance with no cosine, shadowed as the pixel is, and none when the surface faces away from it (which hides it
from that air). A little in front: two rows of cells' depth across a level floor, and a slice
(`FOG_SURFACE_ROWS`), so that the cells a pixel blends, its own and its neighbors', stand above its surface. Cells
reaching below a floor hold the mist that thickens without end beneath it; read at the surface, they striped a misty
floor along the rows and slices (#198's demo). The mist lying on a floor, most of it within that last stretch, so
gets the floor's light and its shadows to the pixel: read from the cells, it got their light at heights the rows and
slices alternate between, which banded a brazier's shadow in it, the bands moving with the camera. Where only the
ambient light lights a mist that stays the same along the view, the grid and the closed form agree (the light
test's haze: 0.1 of 255 apart, on average, between High and Low, as close as two captures without fog).

| `VolumetricFogQuality` field | Meaning | Default |
|---|---|---|
| `columns`, `rows` | Cells across the screen and down it: High's 160 × 90 are 12 pixels a side at 1080p | 160, 90 |
| `slices` | Cells along the view, at most 128 (`MAX_SLICES`): a column is lit by one workgroup, in its shared memory | 64 |

`RenderQuality::volumetric_fog` is `None` at Low (the closed form), 80 × 45 × 32 at Medium, 160 × 90 × 64 at High and
Ultra, a column and a row more each for the anchoring. **Memory** does not grow with the screen: four textures of
8 bytes a cell (the cells as this frame lit them, blended, the previous frame's, the light added up) and the
columns' lists (4 bytes × (`max_lights_per_tile` + 1) a column): 3.8 + 1.9 MB at Medium, 30.0 + 15.1 MB at High,
30.0 + 30.1 MB at Ultra. A grid whose lists the GPU cannot bind leaves the mist
lit by the ambient light alone, with a warning. Nothing is made before a fog volume comes into view, and nothing
runs while none is. Cost:
[performance.md](../performance.md#volumetric-fog-198-december-2026).

What it leaves out, by design:

- **Shafts only where the shadow maps have casters**: the static models' shadow meshes. What casts on the screen
  only (characters, a model's `Decor`) casts nothing in the mist; lights without `casts_shadows` light the mist
  through walls ([Shadows](#shadows)).
- **The mist dims no light**: neither the light reaching the surfaces in it, nor the light reaching its own depths
  (it does not shadow itself); thick mist shows brighter than Cycles' ([Light test](#light-test)).
- **Above the grid**, only the ambient and directional lights light the mist: a light standing more than 2 m above
  everything in view lights none there.
- **A cell's detail**: a light, a shaft's edge or a margin is softened over a cell, 12 pixels at High in 1080p, 24 at
  Medium; and the background shows unfogged, as with the closed form.

### Shadows

Implemented ([issue #82](https://github.com/PolyFacto/Fresnel/issues/82),
[ADR 0052](../decisions/0052-screen-space-shadows.md); made stable, smooth and cheap by
[issue #83](https://github.com/PolyFacto/Fresnel/issues/83), [ADR 0053](../decisions/0053-shadow-pass.md); casters
hidden behind nearer sprites by [issue #108](https://github.com/PolyFacto/Fresnel/issues/108),
[ADR 0054](../decisions/0054-shadows-of-hidden-casters.md); meshes casting through shadow maps by
[issue #126](https://github.com/PolyFacto/Fresnel/issues/126), [ADR 0061](../decisions/0061-shadow-meshes.md);
chosen per model by [issue #134](https://github.com/PolyFacto/Fresnel/issues/134),
[ADR 0073](../decisions/0073-shadow-casting-setting.md); spot and area lights' maps by
[issue #184](https://github.com/PolyFacto/Fresnel/issues/184), [ADR 0079](../decisions/0079-spot-and-area-lights.md);
every light casting them where it lights by [issue #223](https://github.com/PolyFacto/Fresnel/issues/223),
[ADR 0083](../decisions/0083-shadows-by-place.md)).
Two ways, per object of a model, decided by its Blender
collections and its pack settings' `shadow`:

- What a **static** model renders and collides (`object`, the default), or its collision standing for all of it
  (`collision`), casts through its **shadow mesh**, exported with the sprite
  ([asset-pipeline.md](../asset-pipeline.md#shadow-mesh)), into **shadow maps**: exact, out of view included.
- Everything else (`Decor` by default, models set to `screen_space`, characters, animated models, plain sprites)
  exists only as seen from the camera, so its
  shadows are found **in screen space**: each pixel looks towards each light casting shadows through the depth of
  what the frame shows. Where a sprite's surface casts by its mesh, its back depth equals its front: no thickness,
  no screen-space shadow; each surface casts once.

A pass of its own (`shadow_pass.rs`), between the G-buffer and the lighting, at the shadows' resolution (half the
screen's by default), in six steps, after the shadow maps that changed:

0. **Shadow maps** (`shadow_maps.rs`, `shaders/shadow_map.wgsl`): the presentation bakes every entity's shadow
   mesh, placed and turned as its sprite shows it, into one list of world-space triangles (`mesh_casters.rs`),
   again only when one appears, moves, turns, goes or reloads. Each light holding a slot draws them, depth only
   and both sides, into its maps: the directional light into one orthographic map over the box holding every
   caster; a point light into the six faces of a cube around it; a spot light into one perspective frustum over its
   cone, one layer, unless its cone is wider than 120°; an area light, and a spot
   wider than 120°, from its center into a cube whose faces wholly behind the way it shines are left blank (cleared,
   not drawn: it lights nothing there), its cube reaching its range plus half its diagonal. A map is drawn again
   only when its casters or its light changed (moved, turned, its cone resized): still torches cost nothing after
   their first frame, the moving ball draws its six faces each frame, a moving spot its one. The point, spot and
   area lights' maps are runs of layers of one array texture, six for a cube, one for a frustum, a run per slot;
   it grows by doubling, up to 192 layers, every map drawn again when it is packed anew.
1. **Depth** (`shaders/shadow_depth.wgsl`): for each pixel of the shadows, the front and the back of what its
   screen pixels show, in one texture: the front, the nearest; the back, the nearest's, extended by the others
   whose interval overlaps it (never the farthest of all, which would join a leg to the floor behind it into a
   wall); and the normal and motion of the nearest.
2. **Hidden** (`shaders/shadow_hidden.wgsl`): the frame's sprites drawn again, at the shadows' resolution, against a
   depth buffer of their own; a sprite's pixel is kept only behind the back of what the screen shows there by more
   than 3 cm. What remains, the nearest, is the **hidden layer**: the front and the back of the nearest surface
   the screen hides there (a pillar behind a character passing in front of it).
3. **March** (`shaders/shadow_march.wgsl`): first **which lights** (below): the pixel's slots, written beside its
   visibility. Then, for each, the light's shadow map (`shaders/shadow_meshes.wgsl`), read from
   the pixel's position nudged 3 cm along its normal and 3 cm towards the light, comparing the four nearest texels;
   where it is dark, nothing more. Elsewhere, the darker of it and the screen's answer: from the pixel's position,
   nudged 3 cm along its normal, a way towards
   the light: the directional light's `sun_reach_m` long; a point or spot light's up to 30 cm before it, so that its own
   flames never hide it. Both ends are projected onto the screen and `steps` points read along it, crowded near
   the pixel towards the directional light (contact shadows), at both ends towards a point light (what holds it, a
   brazier's bowl), each moved by an interleaved gradient noise of the pixel and the frame. A point is **in
   shadow** when it lies behind what the screen shows there by more than 3 cm and before its back: inside it; or,
   behind it, inside the hidden layer, which only those points read. The way stops at the screen's edge. A surface
   facing away from the light is in its own shadow.
4. **Temporal** (`shaders/shadow_temporal.wgsl`): blended with the shadows' own history (a twentieth of the frame),
   found through the motion where the depth agrees, and kept within the least and the most visibility of the
   5 × 5 pixels around: no trail behind a moving shadow. Each light's history is read from whichever channel the
   previous frame held it in there, and starts again only for a light new to the place or to its slot.
5. and 6. **Blur** (`shaders/shadow_blur.wgsl`): along the rows, then the columns, stopping where the depth jumps
   or the normal turns (`shaders/shadow_edges.wgsl`), each light's shadows averaged with the neighbors' for the
   same light.

The lighting, and the shadows' debug view, then bring them to each pixel of the screen
(`shaders/shadow_mask.wgsl`): the four nearest pixels of the shadows, weighed by how near they stand and how near
their depth is to the pixel's, the pixel taking the lights of the one nearest in depth and the others' values for
the same lights.

**Which lights.** Every light casting shadows in view casts them, wherever it lights
([ADR 0083](../decisions/0083-shadows-by-place.md)): the directional light and each point, spot and area light whose
`casts_shadows` is set holds a **shadow slot** while it stays in view, up to 32 (`shadow_slots.rs`; beyond, the last
light without shadows, and a warning). Each pixel of the shadows then casts those of the `ShadowQuality::max_lights`
lights (at most four, one per channel of the shadows' images) bringing it the most light, unshadowed, whichever way
its surface faces: the directional light by its illuminance; a point light by its intensity, faded by its range, over
the square of its distance; a spot light the same times what its cone lets out towards the place (a spot aimed away
brings nothing there); an area light by its intensity times the cosine from its side, its range measured from its
rectangle. **A light keeps its place until another brings twice as much there** (read from the previous frame's
choice where the depth agrees): flickering fires and the passing ball do not swap a place's lights. A place lights
the lights it did not choose without shadows: the choice depends on the place, never on the camera, so walking
through a level makes no shadow appear or vanish; only a light switched on or off does. A spot light casts from its
position, an area light from its center, and their screen's march is a point light's. **An area light's size does not
widen its penumbra**: its shadows are as evenly soft as a point light's, where Cycles' soften away from what casts
them ([Light test](#light-test) measures by how much).

**More lights at one place than it casts the shadows of is a fault of the level**, as in Unreal: the march marks a
place where a light left out brings a tenth or more of the light casting shadows there, and counts every eighth
pixel each way. The `Shadows` debug view stripes those places in red, the log warns every 5 s with their share of
the screen, the editor's status bar says so, and `Renderer::crowded_shadows` gives the share. Give `casts_shadows`
to the lights that hold the scene (fires, lamps), not to fill lights overlapping them.

**Thickness.** Packed sprites know theirs: the Blender render script renders, from the far side, the farthest
surface of the model along the view at each pixel, the **back depth** layer
([asset-pipeline.md](../asset-pipeline.md#rendering-sprites-from-blender)), with no work for the artist. The sprite
pass writes the back depth less the depth into the ORM target's alpha. Hollow shapes count as filled from their
front to their back (a bowl, a cart), which their shadows show only from below. Plain sprites have no back:
`Shadows::thickness_m` stands for it (0.5 m by default). A single thickness for every sprite was tried and refused:
none suited both a pillar under a low sun (0.5 m broke its shadow) and a brazier's legs (2 m made them walls).

```rust
// The player's settings: the shadows at Low, one more light casting them.
let quality = RenderQuality {
    shadows: Some(ShadowQuality { max_lights: 3, ..QualityPreset::Low.quality().shadows.unwrap() }),
    ..QualityPreset::Low.quality()
};
world.insert_resource(quality);
// The scene's look: plain sprites half a meter thick, the sun's shadows up to 6 m long.
world.insert_resource(Shadows { thickness_m: 0.5, sun_reach_m: 6.0 });
```

| Image | Format | Per pixel of the shadows |
|---|---|---|
| Front and back, this frame's and the previous one's | `Rg32Float` | 16 bytes |
| Hidden layer: front and back | `Rg32Float` | 8 bytes |
| The hidden pass's depth buffer | `Depth32Float` | 4 bytes |
| Normal and motion of the nearest | `Rgba16Float` | 8 bytes |
| Visibility found, blurred along the rows, then the columns | `Rgba8Unorm` | 12 bytes |
| History, this frame's and the previous one's | `Rgba16Float` | 16 bytes |
| The pixel's slots, this frame's and the previous one's: 6 bits a channel, and `CROWDED` | `R32Uint` | 8 bytes |

72 bytes per pixel of the shadows: 37 MB at 1080p at half resolution, 149 MB at 4K (four times as much at full
resolution), made again with the window's size and the resolution, freed while the shadows are off.

The shadow maps, `Depth32Float`, while a mesh casts (a texel of each otherwise, and while the shadows are off):

| `ShadowQuality` (the player's) | Low | Medium | High | Ultra |
|---|---|---|---|---|
| `sun_map_px`: the directional light's map, a side | 1,024 (4 MB) | 2,048 (16 MB) | 2,048 (16 MB) | 4,096 (64 MB) |
| `point_map_px`: each face of a point light's cube, a side; six faces a point or area light casting shadows in view, one a spot | 256 (1.5 MB a cube) | 256 (1.5 MB a cube) | 512 (6 MB a cube) | 512 (6 MB a cube) |

| Debug | Shows |
|---|---|
| `Shadows` | The picture in grey, each light's shadows tinted with its slot's color (eight, repeating), a circle of that color around each point, spot or area light holding a slot, and red stripes where more lights casting shadows meet than a place casts the shadows of |
| `LightAlone` | The picture with white base colors |
| `Thickness` | The thickness each pixel holds: black none, white 2 m or more, magenta unknown |

**Limits, by design** ([ADR 0052](../decisions/0052-screen-space-shadows.md),
[ADR 0054](../decisions/0054-shadows-of-hidden-casters.md)), for what casts in screen space only (not the static
models' meshes, [ADR 0061](../decisions/0061-shadow-meshes.md)): what the camera does not see casts nothing, neither a
caster out of the screen (pan until a pillar leaves the view: its shadow vanishes) nor one behind two nearer
surfaces (a character in front of a barrel in front of a pillar: the hidden layer keeps the barrel); a shadow is at
most `sun_reach_m` long under the directional light; at most four lights cast shadows at one place; at half resolution,
details thinner than two pixels cast soft shadows, and the shadows beside a silhouette shimmer a little as the camera
moves ([Steadiness](#steadiness)). The meshes' own: the directional light's map spans every caster,
its texels growing with the level (8 mm across 16 m at 2,048: a large world would need cascades); an animated model
casts in screen space, its mesh not following its animation. Costs:
[performance.md](../performance.md#shadow-pass-83-december-2026), for the hidden layer
[performance.md](../performance.md#hidden-layer-108-december-2026), and for the shadow maps
[performance.md](../performance.md#shadow-meshes-126-december-2026).

### Reflections

Implemented ([issue #193](https://github.com/PolyFacto/Fresnel/issues/193),
[ADR 0084](../decisions/0084-reflections.md)). Polished and wet surfaces show what stands on and around them, where
the screen holds it: **screen-space reflections**, two passes before the lighting (`reflection_pass.rs`).

A surface reflects by its **roughness** and **metallic** alone, which the G-buffer holds: no layer, no mask. Polished
metal mirrors the scene at full strength; a polished non-metal (wet stone, water) sends back about 7 % of it from the
usual angle, so that in a dark place only what glows or is brightly lit shows in it. A wet floor is a
[decal](#decals) lowering the roughness and flattening the relief under it (pack setting `flattens: true`), as the
test scene's `puddle`: laid over a bumpy floor's relief instead, its reflection would blur away.

1. **The rays** (`shaders/reflection_trace.wgsl`, `render.reflections.trace`), at the screen's resolution or half of
   it. Each pixel smoother than the place's **max roughness** (0.6 by default, [below](#reflections-by-place))
   reflects the view about its normal and walks that way through the
   G-buffer's depth: the camera being orthographic, a straight way in the world is straight on the screen and in
   depth, and the ray is plain interpolation. It starts 2 cm off the surface and goes `Reflections::reach_m` (12 m)
   or to the screen's edge. **It skips nothing, however small** ([issue #248](https://github.com/PolyFacto/Fresnel/issues/248)):
   - **The depths are first brought down into a pyramid** (`depth_pyramid.rs`, `shaders/depth_pyramid.wgsl`,
     `render.reflections.depths`): six levels at most, each holding the nearest depth of the 2 × 2 squares of the
     finer one (3 wide where a side is odd), down to squares of 64 pixels, in `R32Float`. A ray in front of a
     square's nearest depth is in front of everything in it and crosses it in one stride, then tries a coarser
     square as it leaves the one this square is a quarter of; a square it may go behind something in is read a
     level finer, down to the pixels of the screen. Empty stretches cost a few reads, and every pixel where the ray
     may meet something is visited. (Thirty-two depths spread along the ray, as before, were up to 30 pixels apart: a
     flame was found by some rays and missed by their neighbors.)
   - **Behind what a pixel shows by more than 2 cm, the ray has entered it if it lies before its back**: the
     thickness the G-buffer holds ([Shadows](#shadows)), 10 cm at least (a silhouette's falls to nothing), and
     `Shadows::thickness_m` where the G-buffer holds none: plain sprites, and **the static models casting their
     shadows by their mesh** ([ADR 0061](../decisions/0061-shadow-meshes.md)), whose thickness is left out for the shadows' sake.
     Those were hollow to the rays: one passing under a brazier's bowl went through it and brought back the fire
     above, which is what broke a flame's reflection into blocks.
   - **Entered through its front**, it takes the light where it crossed that front. **Entered from behind or below**
     (it was already behind the thing, beyond its back, and comes into it: the underside of a bowl, which the camera
     does not see), it takes the light of the edge it went under, the nearest the screen shows of that underside,
     not the light of what stands above.
   - **Behind something beyond its back, the ray goes on behind it**, a pixel at a time at first, then by strides a
     quarter as long as it has gone so: what shows past something whose back is a guess need not be found to the
     pixel.
   - **`steps` is the most depths a ray reads** (128 on every preset). Most rays read a few tens. One that has
     read half of them (along the silhouette of something nearer, which the pyramid cannot stride over) hurries:
     each read then takes it at least as far as reaching its end with those left asks, pixels unread, as all rays
     did before. It still finds the wall behind a character's arm, and may miss something small on the way.

   Where it entered, it takes **the light buffer as the previous frame left
   it**, found through the motion the G-buffer holds there, and brought under this frame's exposure: no copy, the
   reflections of reflections for free, and under the temporal anti-aliasing a light already steadied. Reflections
   are a frame late. A ray leaving the screen, entering nothing, or hitting what was off the screen at the previous
   frame finds nothing. Each ray keeps how far it went and how far it can be **trusted** (0 to 1): fading over the
   last 8 % of the screen before each edge, and over the last 0.2 of roughness before the max roughness (from 0.4
   to nothing at 0.6 by default).
2. **A surface's fine relief is smoothed for its reflection**: the ray reflects about the mean of the normals of
   the 3 × 3 pixels around, two pixels apart, that face the same way, and their spread widens the lobe (Kaplanyan and
   Hill, 2016). A stone floor's bumps, a pixel wide, would otherwise break a fire's reflection into sparks that
   flicker as the camera moves. A bumpy polished floor's reflection reads as blurred, not rippled.
3. **The gathering** (`shaders/reflection_gather.wgsl`, `render.reflections.gather`), at the screen's resolution.
   Each pixel takes the rays of twelve pixels around it and its nearest, over a disk as wide as its roughness'
   lobe is at the distance the rays went (`0.57 × alpha × distance`, in pixels: a meter is as many pixels anywhere on
   an orthographic screen), among those started from its own surface (within 5 cm of its plane, told from the depths
   alone, and their normals within 26° of its own): a foot's reflection is sharp where it touches the floor and blurs
   away from it. A ray far brighter than the others weighs no more than they do. Where the disk is under half a pixel
   of the rays, the nearest rays alone, blended by how near each starts: one ray at full resolution, four at half.
   **No noise, no history**: a still picture does not change. The trust it gives is multiplied by the place's
   **intensity** (1 by default).
4. **The lighting** ([Lighting pass](#lighting-pass)) takes the result as its environment's reflection, by how far
   it can be trusted, in place of the ambient light's reflected term, weighed as that term is (Karis's fit, the
   surface's reflectance); the ambient occlusion dims the ambient light's part only. Direct light and its highlights
   do not change; the fog and the exposure apply after, as to the rest of the lighting.

```rust
// The game's look: how far a ray goes.
world.insert_resource(Reflections { reach_m: 6.0 });
// The player's settings: what they may cost, or `None` for the ambient light's reflection alone.
world.insert_resource(RenderQuality {
    reflections: Some(ReflectionQuality { resolution: ReflectionResolution::Full, steps: 128 }),
    ..QualityPreset::High.quality()
});
```

#### Reflections by place

Two fields of a volume's look ([Post-processing](#post-processing),
[issue #249](https://github.com/PolyFacto/Fresnel/issues/249)) say how a place reflects, without touching its
models: a damp crypt, a dry hall. They are blended at the camera's target as the exposure and the bloom are, so
they hold for the whole screen, and fade as the camera crosses a volume's margin.

| `PostProcess` field | Meaning | Default |
|---|---|---|
| `reflection_intensity` | How much of a reflection found on the screen is laid, from 0 to 1: at 0.5, half of it and half of the ambient light's reflection; at 0, the ambient light's alone, and no ray is sent | 1 (`Reflections::DEFAULT_INTENSITY`) |
| `reflection_max_roughness` | The roughness reflections fade out at, from 0 to 1 (`PostProcess::MAX_REFLECTION_ROUGHNESS`), the fade starting 0.2 under it (`Reflections::FADE_SPAN`). Higher, rougher metal (a barrel's hoops, a brazier's bowl) reflects what stands around it | 0.6 (`Reflections::DEFAULT_MAX_ROUGHNESS`) |

```rust
// A damp crypt: its rough metal reflects too, everything a little less than a mirror would.
PostProcess { reflection_intensity: Some(0.8), reflection_max_roughness: Some(0.85), ..PostProcess::default() }
```

**This steps away from the reference on purpose**: Blender has no such settings, and the defaults are what compares
with Cycles; the light test keeps them. **A higher max roughness costs**: every pixel under it sends a ray and
gathers thirteen, with no more taps for the wider lobes. At 1, the whole screen does: 0.37 ms for 0.17 at 1080p at
half resolution, and a little more shimmer on small rough metal as the camera moves
([performance.md](../performance.md#reflections-by-place-249-december-2026)). Rough non-metals (stone, wood)
reflect about 4 % of a blur as wide as the ambient light's: raising the max roughness for them pays the cost for
nothing to see.

**Images**, made when the reflections turn on and with the window's size and the resolution, freed while they are
off (the lighting then reads one texel standing for nothing): the rays' light and trust (`Rgba16Float`) and their
length and widened roughness (`Rg16Float`), 12 bytes a pixel of the rays; the gathered reflections (`Rgba16Float`),
8 bytes a pixel of the screen; the depth pyramid (`R32Float`), 4 bytes for a third of the screen's pixels. 26 MB at
1080p and 101 MB at 4K at half resolution, 44 MB and 177 MB at full.

| Debug | Shows |
|---|---|
| `Reflections` | The gathered reflections alone, tonemapped, blended over grey by how far they are trusted: grey where no ray found anything, and everywhere while they are off |
| `Roughness` | What reflects: black polished, white matte |

**Limits, by design** ([ADR 0084](../decisions/0084-reflections.md)): what the camera does not see is not reflected,
neither what is off the screen (a reflection fades out where its source nears the screen's edge; tall things near the
top lose theirs first), nor what stands behind something else, nor the far side and the underside of things (what a
ray enters from behind or below gives the light of the edge it went under: dark under a bowl, as it is, and a guess
elsewhere). The ambient light's reflection stands wherever a ray found nothing. **A static model's back is a guess**
(`Shadows::thickness_m`, half a meter): a ray passing under something that overhangs (a brazier's bowl on its legs)
by less counts as entering it, so its dark reflection reaches down to its feet where Cycles shows the floor between
them; what shows through the gaps of such a model is not reflected. Reflections are a frame late: read through the motion the G-buffer holds, they stay in place as the camera pans
(measured at a pixel a frame, no pixel behind), and take the fog between what they show and the camera, not the fog between it and the surface. Low has none. Costs
and steadiness: [performance.md](../performance.md#reflections-rays-that-skip-nothing-248-december-2026).

### Bloom

Implemented ([issue #80](https://github.com/PolyFacto/Fresnel/issues/80),
[ADR 0046](../decisions/0046-physically-based-bloom.md)). Bright parts of the image glow softly around them, as
through a real lens: a fire, emission, a highlight on polished metal. Each pixel spreads a share of its light,
`intensity`, over blurred copies of the image and keeps the rest: **no threshold**, light is moved, never added, so
only what is much brighter than white leaves a visible glow.

```rust
// A misty dungeon: a stronger glow, reaching further. The look is the game's; what it costs is the player's.
world.insert_resource(Bloom { levels: 7 });
world.spawn((
    Volume::new(VolumeShape::Everywhere),
    PostProcess { bloom_intensity: Some(0.12), ..PostProcess::default() },
));
```

| The look | Meaning | Default |
|---|---|---|
| `PostProcess`'s `bloom_intensity`, a volume's ([Post-processing](#post-processing)) | The share of each pixel's light spread around it, from 0 to 1; more than a few hundredths reads as fog. At 0, no pass runs. A place can glow more than another: a misty crypt, a dry clearing | 0.08 (`Bloom::DEFAULT_INTENSITY`) |
| `Bloom`'s `levels`, a resource | How far the glow reaches: the coarsest copy is `2^levels` times smaller than the screen, each level doubling the reach; at least the first of the resolution, at most what the screen's size allows. Game-wide: it sizes the bloom's textures | 6 |

| `RenderQuality`'s `bloom` (the player's) | Meaning |
|---|---|
| `Some(Half)` | The finest copy at half the screen's width and height: Medium, High, Ultra |
| `Some(Quarter)` | At a quarter: half to a third of the cost, without the glow's tightest edge (a highlight of a few pixels blooms less): Low |
| `None` | No bloom: no pass runs, the output reads no level; the levels stay in memory for when it comes back |

After the lighting, `render.bloom` (`bloom_pass.rs`, `shaders/bloom.wgsl`), after Jimenez ("Next Generation Post
Processing in Call of Duty: Advanced Warfare", 2014):

1. **Down**: the light buffer brought to the first level, then each level to the next, half its size, by 13 samples
   covering 6×6 texels: every texel around counts, nothing between samples is skipped. The first step reads the
   light buffer's 36 texels one by one, with the same weights, and weights each by `1 / (1 + luminance)` (Karis's
   average): a texel far brighter than all around it, a highlight thinner than a pixel, spreads no more light than
   one about as bright as white, so it does not flicker as it moves. At `Quarter`, the first step averages the 4×4
   texels of a pixel instead, each weighted the same way.
2. **Up**: from the coarsest, each level blurred by a tent filter over 3×3 of its texels (four samples, each
   blending four texels) and added to the finer one by the GPU's blending: the finest level holds the sum of every
   level.
3. **Blend**, in the output: `light × (1 − intensity) + average of the levels × intensity`, the finest level read
   through the same tent filter at the screen's resolution, before tonemapping.

Levels are counted from the screen: at 1080p the finest is 960×540, the coarsest 30×16; at 4K, 1920×1080 and
60×33. The glow keeps its size on the screen at every resolution. The levels are one texture of the light
buffer's format, a mip per level (2.8 MB at 1080p at `Half`), made again with the window's size and when the
levels or the resolution change. Cost: [performance.md](../performance.md#bloom-80-december-2026).

### Post-processing

Implemented ([issue #188](https://github.com/PolyFacto/Fresnel/issues/188),
[ADR 0080](../decisions/0080-volumes-and-post-processing.md)). A place's look: its exposure, its bloom, and a grading
with Blender's own nodes, so that what the founder grades in Blender's compositor copies over number for number. The
look is a component, `PostProcess`, next to a [`Volume`](volumes.md): a scene's **global volume** (`Everywhere`)
gives the game's look; a crypt's box, a clearing's cylinder change it where the camera looks, faded across their
margins. Every field is optional: a volume changes what it names and leaves the rest to the volumes below it, then to
the defaults.

```rust
// The game's look: its exposure, everywhere.
world.spawn((Volume::new(VolumeShape::Everywhere), PostProcess::with_exposure(2.5)));
// A crypt: colder, darker, the colors faded, over 2 m around its walls.
world.spawn((
    Position::new(Vec3::new(12.0, 4.0, 0.0)),
    Volume { margin_m: 2.0, priority: 1, ..Volume::new(VolumeShape::Box { size_m: Vec3::new(8.0, 6.0, 3.0), heading: 0.0 }) },
    PostProcess { temperature_k: Some(4200.0), gain_base: Some(0.6), saturation: Some(0.75), ..PostProcess::default() },
));
```

| `PostProcess` field | Meaning | Default (neutral) |
|---|---|---|
| `exposure_ev100` | The exposure ([Lighting](#lighting)) | 0 |
| `bloom_intensity` | The bloom's share ([Bloom](#bloom)) | 0.08 |
| `reflection_intensity`, `reflection_max_roughness` | How much of a screen-space reflection is laid, from 0 to 1, and the roughness reflections fade out at, from 0 to 1 ([Reflections by place](#reflections-by-place)) | 1, 0.6 |
| `temperature_k`, `tint` | Blender's Color Balance in *White Point* mode, its input temperature and tint: the white of the light the picture is taken under, brought back to white. A warm light (3,200 K) gives a colder picture; above 10, the light is taken as greener and the picture turns magenta. 1,800 to 100,000 K, −150 to 150 | 6,500 K, 10 |
| `lift_base`, `lift_color`; `gamma_base`, `gamma_color`; `gain_base`, `gain_color` | Blender's Color Balance in *Lift/Gamma/Gain* mode, each a base value and a color as Blender shows them: lift = base + color, gamma and gain = base × color, per channel. Lift raises the darks, gamma the middle tones, gain scales everything; beyond 1 they work on light above white, as in Blender | 0 and white, 1 and white, 1 and white |
| `saturation` | Blender's RGB to BW node mixed with the image by this factor, unclamped: 0 grey, 1 as it is, above 1 richer | 1 |
| `vignette` | How much darker the corners show, from 0 to 0.99: the light falls as a lens' (cos⁴), from the center to the corners | 0 |
| `film_grain` | Animated grain over the picture, its strength: about 0.05 reads as film, 0.2 as an old camera | 0 |

The renderer reads one resource, **`FramePostProcess`**, the look of the frame: every field resolved, blended from
the volumes at the camera's target each frame (`render.post_process`, after the volumes are weighed); nothing else
writes it. `Tonemapping` and `Bloom`'s `levels` stay game-wide resources; `RenderQuality` is never touched: every
preset keeps every effect. Scenes save it as any component (`PostProcess: (exposure_ev100: 2.5, saturation: 0.8)`,
[scenes.md](scenes.md)); scripts read and write it ([scripting.md](scripting.md)).

**In the output pass**, on the exposed light, no pass added, in this order:

1. the [bloom](#bloom) blended in;
2. the **vignette**: `1 / (1 + r² s)²`, `r` the distance from the center over the half-diagonal (1 in the corners),
   `s` so that the corners keep `1 − vignette`;
3. the **white balance**: a 3 × 3 matrix the CPU computes from the frame's temperature and tint, as Blender 4.5 does
   (`post_process/white_balance.rs`): each white from Robertson's isotemperature lines (Wyszecki and Stiles' table,
   interpolated by mired), the tint moving it along the isotherm by tint / 3,000 in CIE 1960 *uv*, then Bradford's
   adaptation from that white to the neutral one, in Rec. 709 through IEC 61966-2-1's matrix. Implemented from the
   published method and data (Blender's code is GPL); within 0.001 % of Blender's own matrices, tested against them
   (`post_process/blender_white_balance.py` writes them);
4. the **lift, gamma and gain**: `pow(linear(max(encoded(x) (2 − lift) gain + (lift − 1) gain, 0)), 1 / gamma)`,
   `encoded` the sRGB encoding, extended above 1: Blender's own formula, within 0.03 % (Blender's identity is
   0.02 % from its input). The CPU folds the frame's values into one slope, offset and power per channel;
5. the **saturation**: `max(mix(luminance, x, saturation), 0)`, Rec. 709's luminance;
6. the [tonemapper](#output); then the **film grain**, in the last pass that dithers (the output, or FXAA's or
   SMAA's last), so that nothing smooths it: triangular noise from a hash of the pixel and the frame, the same in
   every channel, strongest in the middle tones (`4b(1 − b)` of the encoded brightness), before the dithering.

**Checked against Blender** ([Light test](#light-test)): sixteen colors from black to white through the whole
chain, captured from the shader on the GPU, against Blender 4.5's compositor: 0.09 of 255 apart at most, the
dithering's own noise. The light test's graded shots stand as close to Cycles as its ungraded ones.

**Previewing a look in Blender** (the same numbers, the same picture): in the compositor, after the render layers,
an **Exposure** node at `log₂(683 / 1.2) − EV100` (9.15 − EV100), a **Color Balance** node in *White Point* mode (the
temperature and tint), a **Color Balance** node in *Lift/Gamma/Gain* mode (the six inputs), then an **RGB to BW**
node and a **Mix** node (*Mix*, clamp off) from its grey to the image by the saturation; Color Management's view
transform **AgX**, look *None*, exposure **0**. Blender has no node for the vignette and the grain: judge them in the
game. Grading the exposed light keeps a lift of 0.05 meaning the same in a crypt and in the sun.

Cost: [performance.md](../performance.md#post-processing-188-december-2026).

### Output

The frame's image is the light buffer, blended with its [bloom](#bloom) and [graded](#post-processing), through the
**tonemapper** the `Tonemapping` resource chooses
(`render.output`, `output_pass.rs`, `shaders/tonemapping.wgsl`,
[ADR 0045](../decisions/0045-tonemapping-and-dithering.md)): light far above white rolls off toward it instead of
clipping, and middle grey (0.18) shows as it is with either curve.

| Tonemapper | Look |
|---|---|
| `AgX` (default) | Blender 4's default view transform, as Godot approximates it: within 2/255 of Blender 4.5 on average, 15/255 at most in very bright saturated colors. Bright colors pale toward white keeping their hue: a fire's core goes white, its edges stay orange |
| `AcesFilmic` | ACES 1.0's rendering and sRGB output, in Stephen Hill's fit, its input scaled to keep middle grey: more contrast and saturation; very bright colors drift toward yellow, cyan or magenta on their way to white |

Everything the frame shows goes through it, the `ClearColor` included (black stays black); in the debug view, the
light alone, the emission, the bloom alone and the picture under the lights per tile too, the G-buffer's layers
not. The bloom too spreads over everything shown, the `ClearColor` included.

The image is then **dithered** for the 8-bit surface (`dither.wgsl`): triangular noise of at most one step of 255
added to each pixel's sRGB encoding, from a hash of the pixel, so that it never flickers. Gradients that would show
bands (a torch's light fading on a smooth floor) show a grain too fine to see; black and white stay exact. With
edge [anti-aliasing](#anti-aliasing) (FXAA, SMAA), the output writes the image sRGB-encoded into an image of its own
instead, and the anti-aliasing dithers what it smooths; the temporal anti-aliasing runs before the bloom, and the
output dithers into the surface as without anti-aliasing.

The debug lines are drawn over the image, then an editor's [grid](#editor-ui), then the silhouettes of what
[shows through](#showing-through), then the
[screen text](#screen-text), then the profiling overlay: none of them is tonemapped, dithered nor smoothed.

### Anti-aliasing

Implemented ([issue #91](https://github.com/PolyFacto/Fresnel/issues/91), [ADR 0047](../decisions/0047-anti-aliasing.md)). A sprite
shows on a pixel where its image covers more than half of it: its edges are hard and stair-stepped.
`RenderQuality`'s `anti_aliasing` chooses what smooths them: FXAA and SMAA after tonemapping, looking at the image the screen
shows (`render.anti_aliasing`, `anti_aliasing_pass.rs`); the [temporal anti-aliasing](#temporal-anti-aliasing)
before the bloom, on the light (`render.taa`, `taa_pass.rs`).

```rust
// High, but with the cheapest smoothing: a custom profile.
world.insert_resource(RenderQuality { anti_aliasing: AntiAliasing::Fxaa, ..QualityPreset::High.quality() });
```

| `AntiAliasing` | Smooths | Cost at 1080p and 4K, memory at 1080p |
|---|---|---|
| `Smaa` | SMAA 1x (Jimenez et al., "SMAA: Enhanced Subpixel Morphological Antialiasing", 2012), its High preset, ported from the reference implementation (MIT, `smaa/LICENSE.txt`), in three passes (`smaa_pass.rs`, `smaa.wgsl`): the edges found by luma, each edge's shape measured against the precomputed area and search textures (`smaa/area.bin`, `smaa/search.bin`), each pixel blended only across its edge. Silhouettes smooth, the inside of sprites sharp | 0.07 ms, 0.29 ms; 21 MB |
| `Fxaa` | FXAA (Lottes, 2009), its quality algorithm, in one pass (`fxaa_pass.rs`, `fxaa.wgsl`): each pixel on an edge blended with its neighbor across it, by how far it lies from the edge's ends, searched up to 25 pixels each way. Half SMAA's cost; softens fine detail inside sprites a little. For the Low preset | 0.04 ms, 0.19 ms; 8 MB |
| `Taa` (default) | Temporal anti-aliasing, before the bloom ([below](#temporal-anti-aliasing)): smooths edges and steadies the detail inside sprites and the thin highlights; softer, and what changes fast may trail for twenty frames or so | 0.09 ms, 0.49 ms; 41 MB, and the G-buffer's motion |
| `Off` | Nothing: the output draws into the surface, no pass runs | Nothing |

Costs on the reference GPU ([performance.md](../performance.md#anti-aliasing-91-december-2026)).

- **What it reads**: the output writes the frame's image tonemapped and sRGB-encoded into an image of its own
  (`Rgb10a2Unorm`, 10 bits a channel), so that contrasts and blends follow what the eye sees and the dithering
  after the smoothing still breaks gradients' bands. The last pass dithers into the surface; the debug lines are
  drawn in it, after the smoothing. The debug view is smoothed too.
- **Made again** with the window's size and when the method changes; freed when it is off.
- **What it does not fix**: as the camera moves, detail a texel wide inside sprites (a pillar's flutes, a barrel's
  staves, the floor's joints) lands on a pixel's center or between two, and shimmers; edge anti-aliasing never
  sees it. Sprites rendered twice as large and reduced when packed have those edges smoothed in every layer
  ([ADR 0049](../decisions/0049-supersampled-sprite-renders.md)), and the pages' mipmaps steady them when drawn
  smaller ([Animated sprites](#animated-sprites), [ADR 0048](../decisions/0048-sprite-mipmaps.md)), except the
  highlights of polished metal, thinner than a pixel.
  Specular anti-aliasing (widening GGX's lobe where the normal varies within a pixel) and snapping the camera to
  whole pixels were tried and turned down ([ADR 0047](../decisions/0047-anti-aliasing.md)); the temporal
  anti-aliasing steadies it (below), and specular anti-aliasing will be tried again, from mipmapped normals
  ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)).

#### Temporal anti-aliasing

Implemented ([issue #94](https://github.com/PolyFacto/Fresnel/issues/94),
[ADR 0050](../decisions/0050-temporal-anti-aliasing.md)), the default: `AntiAliasing::Taa` (`taa_pass.rs`, `taa.wgsl`; Karis, "High Quality Temporal Supersampling", 2014; Salvi, "An
Excursion in Temporal Supersampling", 2016). Each pixel shows an average of the last twenty frames or so, each seen
through the camera moved by a different fraction of a pixel: edges and detail thinner than a pixel are averaged
over the pixel's area, as a still image rendered at many times the resolution would show them.

- **Jitter**: the projection moves within a pixel at each frame, through eight positions of the Halton sequence (bases
  2 and 3), centered. Everything drawn into the G-buffer and lit moves with it; the debug lines and the profiling
  overlay, drawn after, do not (`steady_clip_position` in `view.wgsl`).
- **Order**: the lighting draws into an image of the pass (`render.taa.lit`, the light buffer's format); the pass
  blends it with the history into the light buffer, which the bloom and the output read as without it, and into the
  next history. The bloom thus spreads steadied highlights. No edge anti-aliasing runs after it.
- **The frame's light, filtered**: a pixel takes from the frame its 3 × 3 texels, each weighed by its distance to
  the pixel's center, the jitter included (`exp(−2.29 d²)`, the Gaussian nearest a Blackman-Harris window): the
  pass is given the jitter in pixels. One texel alone, a point sample the jitter moves, falls on one side of a
  contrasted edge or the other from frame to frame, and made a still picture pulse
  ([issue #228](https://github.com/PolyFacto/Fresnel/issues/228)).
- **Following what moved**: each pixel takes the motion the G-buffer holds ([G-buffer](#g-buffer)) of the nearest of
  its 3 × 3 neighbors, so that an object's edge brings its history along; it reads the history where it stood, with
  a Catmull-Rom filter in five bilinear samples (one bilinear sample would blur it a little more each frame).
- **Against trails**: the history is clipped, along the line to the mean, into the box the 3 × 3 neighbors' colors
  fill this frame (their mean plus or minus 1.25 standard deviations, within their least and most, in YCoCg): what
  a pixel no longer shows (a
  sprite moved away, an animation's new frame, a light moved) leaves its history within a frame, where colors
  differ. Colors are compressed by their luminance (`c / (1 + luma)`) for the blends, so that a highlight neither
  flickers nor smears. Where the pixel was off the screen, the frame's light alone.
- **Blend**: a twentieth of the frame's light, nineteen twentieths of the history. A tenth, and a box of one
  standard deviation, left 2.4 % of a still picture's pixels varying by 4 levels of 255 or more; these leave 0.2 %
  ([Steadiness](#steadiness)).
- **Images**: the frame's light (4 bytes a pixel) and two histories (half floats, 8 bytes each: the frame reads one
  and writes the other), made again with the window's size, the history empty, and when the method turns on; freed
  when it is off. 20 bytes a pixel, 41 MB at 1080p, 166 MB at 4K.

### Debug view

With the `dev` feature, **F4** in the windowed runner (`Renderer::show_next_debug_view`) shows, instead of the
picture, the light alone, the shadows, the volumes, the decals, the lights per tile, then each layer of the G-buffer in turn,
the bloom alone, the motion, the reflections alone, then the picture again; the editor's View menu picks one directly (`Renderer::set_debug_view`,
from `DebugView::ALL`, each with its `name()`). The view shown is logged (`debug view: Normal`) and written in the
[profiling overlay](#profiling-overlay) (`View: Normal`). Where nothing was drawn, the layers show black.

| View | Shows |
|---|---|
| `Picture` | The lit picture |
| `LightAlone` | The light: the picture with white base colors and no emission |
| `Shadows` | The picture in grey, each channel's shadows tinted with its color, a circle of that color around each point, spot or area light holding a channel ([Shadows](#shadows)) |
| `Volumes` | The picture, with each placed volume drawn in cyan lines (a box's edges, a cylinder's rims and sides, a sphere's outline and equator) and its blend margin fainter around it, the shape grown by its margin (a box's corners a little beyond the margin's true, rounded outline); a global volume draws nothing ([volumes.md](volumes.md#debugging)). The presentation system `render.volume_lines` (`dev` only) draws them each frame |
| `Decals` | The picture, with each [decal](#decals)'s box drawn in orange lines and its aim, from the center to the face it projects onto, in yellow; the pixels refusing decals (animated sprites, plain sprites, models packed with `decals: false`) tinted magenta |
| `LightsPerTile` | The heat map of the light culling: the picture in grey under the color of how many lights each tile lists, from blue (one) through green and yellow to red (`max_lights_per_tile`), on a logarithmic scale (with 256: green about 6, yellow about 40); magenta where a tile is touched by more than it lists; the tiles' edges darker; nothing over tiles listing no light |
| `Albedo` | The base color, unlit |
| `Normal` | World-space normals: X, Y and Z as red, green and blue, 0.5 for 0 (a floor is lavender) |
| `Depth` | Depth along the view: white 10 m before the camera's target, black 10 m behind it, a darker contour line every meter |
| `Thickness` | How far what each pixel shows reaches behind it ([Shadows](#shadows)): black none, white 2 m or more, magenta where it is unknown (plain sprites) |
| `Roughness` | Black polished, white matte |
| `Metallic` | White metal |
| `AmbientOcclusion` | Black fully occluded, white open |
| `Emission` | Emitted light, under the exposure, tonemapped |
| `Bloom` | The bloom alone: the average of its levels, tonemapped; black when it is off |
| `Motion` | How far each pixel moved on the screen since the previous frame: right as red, down as green, grey for none, full color at 4 pixels a frame |
| `Reflections` | The [screen-space reflections](#reflections) alone, tonemapped: what each surface mirrors of the screen, grey where no ray found anything or while they are off |

### Light test

Implemented ([issue #180](https://github.com/PolyFacto/Fresnel/issues/180),
[ADR 0078](../decisions/0078-light-test-against-blender.md)). Every light of the engine is checked against Cycles'
render of the same scene, light by light, measured. The scene is reused as lights are added (#182, #183, #190), for
the fog (#197, #198) and for the reflections (#193).

- **The scene**: `examples/light_test/content/scenes/light_test.scene.ron`, which the editor opens: the test
  scene's props ([asset-pipeline.md](../asset-pipeline.md#the-test-scene)) and its plaster wall on a 20 × 20 m
  floor, the test model standing still, three pillars a meter apart in a row across the low sun's way (#198: its
  shafts pass between them through the mist), and for the [reflections](#reflections) (#193) a slab of polished dark
  stone under the test model's feet, before the ball, and a puddle (a decal laying 40 % of its dark color, so that
  the wet stone still shows) on the flags before the pillars; an
  ambient light (a blue sky, a brown ground, 20 lux), three suns (a low
  sun, 1,000 lux 12° up; the noon sun, 100,000 lux 70° up; the moon, 0.3 lux 35° up), three point lights (800 lm
  near the wall, casting shadows; 1,500 lm warm, high, casting shadows; 400 lm blue, of a 2.5 m range, near the
  floor), a spot light (1,500 lm, warm, of a 20 m range, 3 m up on the left beyond the test model, aimed past it at
  the ball in a cone of 50° blended over 0.2, casting shadows: its pool slants across the floor, the test model, the
  ball on its pedestal, the barrel and the pillars casting long shadows towards the camera's right), an area light
  (3,000 lm, cool white, of a 12 m range, a 1.2 × 0.6 m panel 2.6 m up on the camera's side, tilted 45° down towards the polished
  ball, casting shadows: soft light on the rough floor and the wall, its rectangle mirrored in the ball), and the
  brazier's and the test model's eyes' emission (400 and 100 cd/m²). Its global volume is the demo's (the
  meter's exposure, the bloom); the scene holds two grading volumes, spheres of 1 m with margins of 1.5 m, 3 m on
  each side of the camera's target along the screen: a cold, dark one (4,200 K, gain 0.55, gamma bluer, saturation
  0.75) on the left, a warm one (9,000 K, tint 20, lift and gain warmer, saturation 1.15) on the right; and two fog
  volumes, off but in the fog's shots: a mist lying on the floor around the barrel and the pillar, right of the
  camera's target, which stays clear (a box of 2.6 × 3.4 × 1 m turned by 30°, a margin of 1 m; density 0.6 at
  0.1 m, falloff 0.35 m, a little blue, broken up by [noise](#fog-noise): its height ± 15 cm, its density ± 80 %,
  in swirls of 1 m), and a haze everywhere (density 0.04 at the floor, falloff 3 m), even; and two places with their
  own [ambient light](#the-ambient-light-by-place) (#194), off but in their shots, boxes turned to the screen with
  margins of 1.2 m that cross between them, where the polished ball stands: a crypt on the left (the test model, its
  slab, the brazier; 5 lux, colder and greyer) and a courtyard on the right (the pillars, the barrel, the puddle;
  80 lux under a bright blue sky).
- **The demo**, `cargo run -p fresnel_platform --example light_test --release --features dev,profiling`: Space goes
  to the next shot (each light alone, the emission alone, every light under each sun, then each fog volume under the
  ambient light, then each light but the ambient one and the emission alone in both fog volumes, then every light
  under the low sun in them, then, with the screen-space reflections, the emission alone and every light under each
  sun, then each place alone under the ambient light); 1 switches the ambient light, 2 the sun, 3 the emission, 4 to 9 the point lights, then the spot
  lights, then the area lights, 0 the fog volumes, L the places; S steps through the suns; the up and down arrows change
  the exposure by half a step; the left and right arrows pan the camera by half a meter, up to 3 m, across the grading
  volumes; R the screen-space reflections (off but in their shots: the other shots compare the direct light); P the
  quality preset, T the tonemapper, B the bloom (off at first: Blender has none);
  F4 the debug views. The exposure follows a light meter at the camera's target (where it stands unpanned), set on
  the demo's global volume, so that each light alone shows in the middle tones. "Off" for the ambient light is an ambient light of 0 lux: without any, the renderer lights
  with its white default ([Lighting](#lighting)).
- **Captures**: C, or `--capture-all` (every shot, numbered, then every light under the low sun panned 3 and 1.5 m
  each way, then quits), saves the frame ([Frame capture](#frame-capture)) and a description of it, `shot.json`
  (camera, exposure, tonemapper, the grading the volumes blended, every light on, the ambient light as the places
  on leave it at the camera's target, or inside the place of a place's shot, the fog volumes on, whether the
  reflections are, every decal and every sprite, in the world's units), into `target/light_test/<shot>/`.
- **The reference**: `fresnel_tools light-reference target/light_test --models target/test_scene` builds each
  capture's scene in Blender from its description (`blender/light_reference.py`, the models' own Blender files)
  and renders it with Cycles, about 4 s each on the reference GPU, then writes beside it `blender.png` and
  `comparison.png`: Fresnel | Blender | the difference, red where Fresnel is brighter, blue where it is darker,
  sixteen times stronger; and in `target/light_test/comparison.txt` its numbers: the mean difference of brightness
  (luma, in levels of 255, positive where Fresnel is brighter), the mean of its absolute value, the share of pixels
  differing by 8 levels or more, the mean difference of red, green and blue.

The reference renders what the engine computes, and nothing else: Cycles with **direct light only** (no bounce, no
caustics; **one glossy bounce** for a capture taken with the reflections on, below), 128 samples and the denoiser,
the same orthographic camera, AgX with no look, the same exposure and
grading, through the compositor as [Post-processing](#post-processing) previews it (the view's own exposure 0). The
models' `Collision` collections are hidden. Point and spot lights have no size and no soft falloff; area lights
are unseen by the camera; the sun keeps Blender's
default angle, nearly sharp. The floor is seen by the camera only (`FLOOR_MODELS`): it shadows nothing and hides
nothing, so that what stands on it sees the world's ground below the horizon, as the engine's ambient light's ground
stands for what the floor sends back; and its tiles, which reach under their neighbors, do not shadow each other
along every seam. **The fog volumes** become one *Principled Volume* in a box around the view (80 m wide, from just
under the floor to 15 m up), its density and color blended at each point from the engine's defaults by each volume
as the GPU blends them (the shapes' distances and margins in nodes, each volume's own axes from an empty at its place),
the density at a height as the engine's, its height and density moved by noise as the engine's (the same octaves
from Blender's *Noise Texture* nodes, one a size, weighed the same way: the same swirls' size and contrast, another
pattern); its *Color* the mist's, its *Absorption Color* black, so that it takes out
`density` per meter and scatters back `color` of it. The box casts no shadow, so that the mist dims no light reaching
a surface, as in the engine, and ends just under the floor: below it, the mist would keep thickening and darken the
ground's light.

**With the reflections on** (`reflections` in the capture's description), Cycles renders one glossy bounce: polished
surfaces mirror what stands around them as the direct light shows it, the floor included, which then shows in
reflections as it does to the camera. **Decals lying flat** (the puddle) are their model's plane laid 2 cm above the
ground, over the floor's uneven flags, cut out by its material's alpha, casting no shadow; one laid with a share of
its color (`DecalLayers::albedo`) is that share of its material and, for the rest, a film as smooth that shows the
floor under it. Cycles' reflections show
what the camera does not see (a light's panel out of view, the far side of things) and ripple with a surface's
relief; the engine's show the screen alone and smooth the relief.

**Units.** Cycles counts in watts, the engine in lumens and lux; 683 lm/W converts one into the other
([ADR 0078](../decisions/0078-light-test-against-blender.md)):

| Engine | Cycles |
|---|---|
| `PointLight` of *P* lm | Point of *P* / 683 W, radius 0, soft falloff off |
| `SpotLight` of *P* lm | Spot of *P* / 683 W, *Spot Size* `cone_angle`, *Blend* `cone_blend`, radius 0, soft falloff off, its −Z along `aim()` |
| `AreaLight` of Φ lm | Rectangle of Φ / 683 W, *Normalize* on, *Spread* 180°, `width_m` along its X (`right()`), `height_m` along its Y, its −Z along `aim()`, unseen by the camera |
| `DirectionalLight` of *E* lux | Sun of strength *E* / 683 |
| `AmbientLight` of *E* lux | World of strength *E* / (π · 683), the sky's color above the horizon, the ground's below |
| `emission_nits` *L* | The material's emission strength × *L* / 683 |
| `exposure_ev100` | The compositor's Exposure node, log₂(683 / 1.2) − EV100 (9.15 − EV100) |
| `Fog` | A *Principled Volume*: *Density* the field `density × exp(−(z − height_m) / falloff_m)`, blended by place; *Color* `color`; *Absorption Color* black |
| The grading | Color Balance (*White Point*), Color Balance (*Lift/Gamma/Gain*), RGB to BW and Mix, the same numbers |

Measured in Cycles 4.5: a white matte surface under a sun of strength 1 sends 1/π, under a world of strength 1 and
color 1 it sends 1, at 1 m from a point of 1 W it sends 1/(4π²) within 1 %: the engine's formulas at 683 lm/W.

**Results** (December 2026: Blender 4.5.17, captures at 1280 × 720, High preset, AgX, bloom off; again with the
three pillars for #198, which made the ambient light's shots 2 levels brighter than Cycles' than before: the pillars
hide the sky from the floor around them in Cycles, the engine's ambient occlusion being each model's own; again at
the end of M8, [#190](https://github.com/PolyFacto/Fresnel/issues/190), every shot within 0.1 level of the run
before, the fog's noise moving the fog shots by that much):

| Shot | Mean | Mean absolute | ≥ 8 levels |
|---|---|---|---|
| Ambient | +4.4 | 9.1 | 32 % |
| Low sun | +2.0 | 4.8 | 10 % |
| Noon sun | +2.6 | 3.5 | 7 % |
| Moon | +1.9 | 3.7 | 8 % |
| Point light near the wall | −0.6 | 2.4 | 6 % |
| Point light, high and bright | +0.4 | 4.4 | 10 % |
| Point light of short range | −1.1 | 1.1 | 1 % |
| Spot light | +1.1 | 2.1 | 4 % |
| Area light | −0.3 | 4.4 | 12 % |
| Emission | −1.7 | 1.7 | 6 % |
| Everything, low sun | +1.5 | 4.3 | 10 % |
| Everything, noon sun | +2.7 | 3.5 | 7 % |
| Everything, moon | +0.3 | 4.0 | 12 % |
| Everything, low sun, in the cold volume (−3 m) | +0.2 | 2.4 | 6 % |
| Everything, low sun, its margin (−1.5 m) | +0.6 | 2.8 | 7 % |
| Everything, low sun, the warm volume's margin (+1.5 m) | +1.3 | 4.0 | 10 % |
| Everything, low sun, in the warm volume (+3 m) | +0.8 | 3.8 | 10 % |
| Ambient light, the mist on the floor ([#197](https://github.com/PolyFacto/Fresnel/issues/197)) | +6.2 | 10.2 | 41 % |
| Ambient light, the haze everywhere | +10.0 | 10.9 | 56 % |
| Low sun in both fog volumes ([#198](https://github.com/PolyFacto/Fresnel/issues/198)) | +1.0 | 3.6 | 8 % |
| Noon sun in them | +1.5 | 2.3 | 6 % |
| Moon in them | +0.6 | 2.5 | 6 % |
| Point light near the wall in them | −1.7 | 3.4 | 7 % |
| Point light, high and bright, in them | −2.5 | 5.9 | 17 % |
| Point light of short range in them | −1.2 | 1.3 | 1 % |
| Spot light in them | +1.3 | 2.5 | 6 % |
| Area light in them | +0.1 | 4.7 | 15 % |
| Everything, low sun, in them | +1.5 | 3.4 | 8 % |

The graded shots ([#188](https://github.com/PolyFacto/Fresnel/issues/188)) stand as close to Cycles as the ungraded
ones: the grading adds no difference of its own; what differs is the light's, as in every shot.

The fog shots ([#197](https://github.com/PolyFacto/Fresnel/issues/197)): **the mist lies where Cycles' does, as
thick at the floor and gone at the same height**, the barrel's foot veiled and its top clear in both; **the clearing
stays clear** (left of the camera's target, both renders within 0.1 level of the shot without fog); the margin fades
it in the same place. **The mist is brighter than Cycles'** where it is thick: 19 levels on the floor by the barrel
(τ about 1), 2 at its thin edge, 6 for the haze over the open floor. Cycles lights the mist's depths with the ambient
light the mist above and around has already dimmed, the mist shadowing itself; the engine does not
([Height fog](#height-fog)). Checked apart, in Cycles 4.5: a black floor under a uniform mist of optical depth 0.8
along the view, under a white sky and ground of radiance 1, sends 0.304, where the mist shadowing itself gives 0.298
by integration and not shadowing itself 0.551, the engine's `1 − T`. The rest is the light test's own (the wall, 8
levels brighter without fog, the same with it).

The lights in the fog ([#198](https://github.com/PolyFacto/Fresnel/issues/198), the [volumetric fog](#volumetric-fog)
at High): **every light lights the mist as Cycles' does**, each shot as close to Cycles as the same light without fog,
or closer. The low sun's shafts pass between the pillars and their shadows lie across the mist in both renders; the
spot's cone and the point lights' glows have Cycles' size and brightness; the high, bright point light's glow is a
little darker than Cycles' near the light, where it falls off fast across a cell. The
first version, the mist above the grid lit by the ambient light alone, was 10 levels darker than Cycles under the low
sun, 7 under the noon sun: from far above the scene, the directional light lights the haze all the way down, which the
closed form above the grid now counts. Under the ambient light alone, the grid and the closed form agree where the
mist stays the same along the view (the haze, 0.1 of 255 apart on average); around the floor's mist, the grid follows
the mist the view crosses before the surface, closer to Cycles (1.8 levels above the shot without fog, 2.3 for the
closed form).

The places ([#194](https://github.com/PolyFacto/Fresnel/issues/194),
[the ambient light by place](#the-ambient-light-by-place)): Blender's world is one light everywhere, so each place's
shot is rendered under that place's ambient light, at the exposure the meter finds, and **compared inside the place
alone**; the rest of the picture is lit by the scene's light in the engine and by the place's in Cycles, and
`comparison.txt`'s numbers, taken over the whole picture, say nothing for these two shots. **Each place is lit as
Cycles lights it**, the mean brightness of the floor well inside it, in levels of 255: the crypt (5 lux) 62.1 for
59.5; the courtyard (80 lux) 145.5 for 146.1, its pillar 137.3 for 131.4 and its barrel 104.0 for 98.8, as far from
Cycles as under the scene's ambient light alone (the same floors 137.5 for 131.7 and 139.2 for 140.5, the pillar
126.8 for 121.6: the ambient occlusion, each model's own). Between the two, the engine's floor, wall and polished
ball go from one light to the other across the margins, evenly, without a line.

The spot light moved in [#184](https://github.com/PolyFacto/Fresnel/issues/184) to cast its shadows in view (−0.7,
0.8, 3 % where it stood behind the camera, its shadows hidden behind what cast them).

**What matches**: the units (lit surfaces within 1 to 3 %, the floor and the pedestal within 2 levels under every
sun); the falloff of point lights (the same gradient over the wall); spot lights' cones (the edge in the same
place, as soft, the light inside within 1 level); area lights (the soft light over the floor and the wall, and the
panel's rectangle mirrored in the polished ball, of the same size and brightness); the lights' colors (within 2 levels per channel); the exposure and AgX; the shadows of static models, through their shadow meshes, in shape and place, under the spot light too (the pillar's, the ball's on its pedestal, the barrel's).

**At the end of M8** ([#190](https://github.com/PolyFacto/Fresnel/issues/190)): every light of the engine (the
ambient light, the directional light, point, spot and area lights, emission), alone and together, with and without
the fog, under the grading of the places it crosses, is on average within 3 levels of Cycles (its absolute
difference within 6), apart from the ambient light (+4.4, the ambient occlusion being each model's own) and thick
mist (+6 to +10, the mist not shadowing itself): what differs more than a level or two locally is one of the
differences below, none of them a fault to fix.
M8's demo, the crypt of `examples/minigolf_hole`, uses them all together ([Verification](#verification)).

**What differs, by design**:

- **The height fog is a closed form** ([Height fog](#height-fog)): read where the surface lies, reaching up forever,
  dimming no light, the mist not shadowing itself; Cycles integrates the mist along each ray, and its mist's depths
  get less light. Thick mist shows brighter in the engine (19 levels at an optical depth of 1), thin mist and haze
  close (2 to 6 levels).

- **Point lights stop at their range**, fading before it (`(1 − (d/r)⁴)²`); Cycles' do not. The short-ranged light
  leaves the wall black, where Cycles lights it faintly, and the test model, nearly 80 % of its range away, shows
  less than half as bright as in Cycles. Give a light the range of what it must reach: the test's area light reaches
  12 m, the floor in view; at 8 m, the far floor was 6 levels darker than Cycles'. The spot reaches 20 m: at 8 m,
  its pool faded out 7 m away, beyond the pillar, where Cycles' lights the floor. The short-ranged light and the
  emission, which bring nothing to the light meter's target, are exposed as every light together; adding the area
  light darkened them by one step in #183.
- **Emission lights nothing**: in Cycles the brazier lights the wall and the test model's eyes light its face.
  Give a fire a `PointLight`.
- **Area lights' shadows are a point light's**, cast from the panel's center, evenly soft, where Cycles' soften away
  from what casts them ([ADR 0079](../decisions/0079-spot-and-area-lights.md)): at the end of the barrel's shadow,
  0.9 m from its foot, Cycles' penumbra spans 55 pixels (43 cm) and the engine's 10 (8 cm); the engine's shadow is
  black to its end where Cycles' lightens over its last half; the brazier's legs, sharp in the engine, blur away in
  Cycles. A 1.2 × 0.6 m panel 2.6 m up shows it plainly; a small panel, or one far from what it lights, much less.
  To widen the penumbra by the panel's size when a game needs it (a blocker search, as percentage-closer soft
  shadows).
- **Ambient occlusion is each sprite's own**: what stands near others is not darkened by them (the floor around a
  barrel's foot, the wall beside the pillar, up to 20 levels brighter in the engine). The floor's joints, darkened
  by the tile's own occlusion, are a little darker in the engine than in the reference, whose floor hides nothing.
- **Shadows are softer**: shadow maps are filtered, the screen's shadows blurred; Cycles' lights here are points
  and a nearly sharp sun.
- **What casts in screen space** (animated models, `Decor`) casts only what the camera sees of it: the test model's
  long shadow under a low light (the low sun, the high point light) is missing or short.
- **Shadow meshes' shadows shift on surfaces lit at grazing angles**: the shadow map is read 3 cm off the surface
  along its normal, against acne, which moves the shadow by 3 cm × the tangent of the light's incidence: 5 cm
  (7 pixels) for the pillar's shadow on the wall under the low sun.
- **A sprite's fine relief does not shadow itself**: the pillar's flutes under the low sun, and the shadow of its
  capital on its shaft under the noon sun, are fainter (the pillar 10 to 30 % brighter).
- **Matte surfaces are 2 to 3 % brighter**: the engine adds the specular reflection (4 % for non-metals) to the
  whole diffuse light, where Blender's Principled BSDF takes it out of the diffuse.

#### Steadiness

What a still camera shows of a still scene must not change from frame to frame, and what a slowly panning camera
shows must only move. Temporal methods (the anti-aliasing, the shadows' and the fog's histories) can break that
without any single frame looking wrong, so it is measured
([issue #228](https://github.com/PolyFacto/Fresnel/issues/228)):

- **The run**: `cargo run -p fresnel_platform --example light_test --release --features dev,profiling --
  --capture-run=<view> [--pan-px=<pixels>] [--preset=<low|medium|high|ultra>] [--anti-aliasing=<off|fxaa|smaa|taa>]
  [--no-shadows]` shows the view
  `--capture-all` numbers so (11: every light under the low sun), draws 301 frames for the histories to settle,
  saves 32 frames 7 frames apart into `target/light_test/run/` (`frame_run.rs`), then quits. Seven is no multiple
  of the jitter's eight positions: the captures see each of them. With `--pan-px`, the camera pans to the right all
  along, evenly, by that many pixels between two captures, so that the frames show the same picture moved: by whole
  pixels, or with a fraction (`--pan-px=1.25`, a **drift**), which also shows the picture between two pixels, where
  what is drawn at half resolution falls on other pixels each time. The demo's keys do nothing during a run: nothing changes the scene under it. A capture coming back later than the next is due ends the run with an error.
- **The measure**: `cargo run -p fresnel_tools --release -- steadiness target/light_test/run [--pan-px <pixels>]
  [--region <x>,<y>,<width>,<height>] [--heatmap <file.png>]` moves each frame back by what the camera panned
  (between its pixels for a drift, blending the two nearest: every edge of the picture then varies a little of its
  own, and a drifting run is read against another drifting run, never against a whole-pixel one), then
  logs, in levels of 255 of luma: the mean, 99th percentile and most of the pixels' standard deviation over the
  run, the shares of the pixels varying by 4, 8, 16 and 32 levels or more, and the mean change from a frame to the
  next. The heat map shows where: the picture dimmed, red where it varies (full red at 32 levels). `--region`
  measures a rectangle of the heat map alone, in its pixels: one effect (a spot's cone in the mist, #224), which
  the sprites' edges would otherwise drown.
- **The figure to watch**: the share of the pixels varying by 4 levels or more, still camera, view 11, no shadows,
  1280 × 720: 0.00 % without anti-aliasing, 0.22 % with the temporal anti-aliasing (2.36 % before #228), and 2.66 %
  with the camera panning a pixel between two captures (6.78 % before). A change to a temporal method quotes it
  before and after ([performance.md](../performance.md#temporal-anti-aliasings-steadiness-228-december-2026)).
- **Shadows at half resolution shimmer beside silhouettes as the camera moves**
  ([issue #229](https://github.com/PolyFacto/Fresnel/issues/229)): 1.0 % of the pixels varying by 4 levels or more
  with the camera panning and no anti-aliasing, against 0.01 % without shadows and 0.07 % at full resolution (Ultra);
  nothing with a still camera. A pixel of the shadows stands for 2 × 2 pixels of the screen, and finds its
  shadows at one point, with one normal: its nearest pixel's. Each pixel the camera moves, the grid falls on other
  pixels of the picture, and the pixel or two beside a silhouette or a crease (a pillar's edge, an arm, the floor's
  joints) read their shadows from a pixel of the shadows standing a screen pixel elsewhere: they flip between two
  values, without noise. Under the temporal anti-aliasing it is lost in the resolve's own shimmer
  ([performance.md](../performance.md#shadows-steadiness-229-december-2026)).
- **Reflections at half resolution do the same along the edges of what they mirror**
  ([issue #193](https://github.com/PolyFacto/Fresnel/issues/193)): view 28 (every light under the moon, with the
  reflections) against view 13 (without), 0.70 % of the pixels varying by 4 levels or more against 0.19 % with the
  camera panning and no anti-aliasing, 0.21 % at full resolution (Ultra); nothing more with a still camera
  ([performance.md](../performance.md#screen-space-reflections-193-december-2026)).

## Pipeline stages

1. **G-buffer pass**: opaque sprites (alpha test) and static meshes.
   **Deferred decals** follow it, implemented ([Decals](#decals)) ([issue #102](https://github.com/PolyFacto/Fresnel/issues/102),
   [ADR 0081](../decisions/0081-deferred-decals.md)): a box in the world; each pixel inside it, from the depth,
   changes the G-buffer's layers (albedo, normal, roughness, metallic, emission), never its motion, depth nor
   thickness, so that a scorch mark wraps over the ground and the walls of pre-rendered sprites and is lit like
   them. A stencil mask keeps them off characters.
2. **Shadows**: in screen space, from each pixel towards each light through the depth and the thickness the
   G-buffer holds, in a pass of its own at half resolution, smoothed in time and space ([Shadows](#shadows),
   [ADR 0052](../decisions/0052-screen-space-shadows.md), [ADR 0053](../decisions/0053-shadow-pass.md)).
   Implemented.
3. **Direct lighting** in deferred, PBR (GGX / Cook-Torrance), with **tiled light culling** to support thousands
   of lights. Implemented ([Lighting](#lighting), [Light culling](#light-culling)).
4. **Global illumination** with **radiance cascades** (dedicated milestone, after direct lighting).
5. **Reflections** ([ADR 0084](../decisions/0084-reflections.md), M9), in a pass before the lighting:
   - **screen-space reflections** for polished and wet floors, puddles and metal: one mirror ray a pixel through
     the screen's depth and the sprites' thickness, reading the previous frame's light, gathered over a disk as wide
     as the roughness and the distance to what was hit say. Implemented ([Reflections](#reflections));
   - **the ambient light of the place**, carried by [volumes](volumes.md), where the screen has nothing.
     Implemented ([The ambient light by place](#the-ambient-light-by-place));
   - **water** as a smooth surface under the same rays, once a hole has some
     ([issue #195](https://github.com/PolyFacto/Fresnel/issues/195)).
   Environment maps rendered in Blender and sprites flipped over a water's plane were set aside, for now.
6. **Transparent pass (forward)**: GPU particles, effects, smoke
   ([issue #101](https://github.com/PolyFacto/Fresnel/issues/101)), tested against the sprites' depth.
   **Whatever moves gives its motion** (particles as sprites do), or the temporal anti-aliasing blurs it and leaves
   trails ([ADR 0050](../decisions/0050-temporal-anti-aliasing.md)); whether effects are drawn before its resolve,
   with their motion, or after it, is decided with how effects are made
   ([issue #100](https://github.com/PolyFacto/Fresnel/issues/100)).
7. **HDR post-processing**, driven by [volumes](volumes.md): physically based bloom, exposure, tonemapping,
   white balance, color balance and saturation as Blender's compositor nodes, before the tonemapper, vignette,
   film grain, all in the output pass; height fog in the lighting pass and volumetric lighting in a grid of cells,
   by place ([ADR 0080](../decisions/0080-volumes-and-post-processing.md)). Bloom, exposure, tonemapping, the
   grading, the height fog and the volumetric fog are implemented ([Bloom](#bloom),
   [Post-processing](#post-processing), [Output](#output), [Height fog](#height-fog),
   [Volumetric fog](#volumetric-fog)), the volumes setting the exposure, the bloom's intensity, the grading and the
   mist. Later: depth of field, chromatic aberration, distortion, automatic exposure. The temporal
   anti-aliasing runs first, on the light; edge anti-aliasing after tonemapping ([Anti-aliasing](#anti-aliasing)).
8. Game **UI**.

## GPU device and surface

Implemented ([issue #33](https://github.com/PolyFacto/Fresnel/issues/33)). Games never see wgpu: the windowed
runner of `fresnel_platform` owns the `Renderer`, and games describe what to draw through resources.

| Resource | Meaning | Default |
|---|---|---|
| `ClearColor` | The `Color` shown where nothing was drawn: not lit, not exposed, but tonemapped like the rest | Black (also without the resource) |
| `Tonemapping` | How the exposed light reaches the screen ([Output](#output)) | `AgX` |
| `Bloom` | How far bright light glows around itself ([Bloom](#bloom)) | 6 levels |
| `FramePostProcess` | The frame's look, blended from the volumes' `PostProcess` each frame: exposure, bloom intensity, the reflections' intensity and max roughness, grading ([Post-processing](#post-processing)); read only | `FramePostProcess::DEFAULT` |
| `RenderQuality` | The player's settings ([Quality presets](#quality-presets)): the anti-aliasing (`Taa`, `Smaa`, `Fxaa` or `Off`, [Anti-aliasing](#anti-aliasing)), the bloom's resolution or none ([Bloom](#bloom)), how many point lights the frame and each tile of the screen take ([Lighting](#lighting)) | High: TAA, bloom at half, 4,096 lights, 256 per tile |
| `MipmapBias` | How many levels sharper (below 0) or steadier (above 0) packed sprites' mipmaps are read ([Animated sprites](#animated-sprites)) | 0 |
| `Camera` | What the window shows, and from which angle ([Camera](#camera)) | `Camera::default()` |
| `Assets<Texture>` | The images sprites are cut from, loaded from PNG or `.ftex` files or made in code ([Sprites](#sprites)) | Empty, added by the renderer's systems |
| `Assets<PackedSprite>` | The packed sprites animated sprites play ([Animated sprites](#animated-sprites)) | Empty, added by the renderer's systems |
| `ProjectSettings` | The game's project settings: the renderer reads the sprites' pixels per meter | The default settings (64 pixels per meter) |
| `DebugLines` | Segments drawn over the frame ([Debug lines](#debug-lines)) | None |

Lights are components: `PointLight`, `DirectionalLight`, `AmbientLight` ([Lighting](#lighting)). So is
`ShowsThrough`, on what shows through what hides it ([Showing through](#showing-through)).

`Color` is an opaque linear color (`red`, `green`, `blue`, not sRGB-encoded): the surface encodes it for the
display.

VSync and the frame rate limit are the platform's `FramePacing` resource ([platform.md](platform.md)).

### GPU choice

At startup the renderer lists the GPUs that can present to the window and takes the best kind first (discrete,
integrated, virtual, other, software last), then **Vulkan before DX12**. Each candidate is logged at debug level,
the chosen GPU at info level (name, kind, API, driver). The `FRESNEL_GPU_BACKEND` environment variable (`vulkan` or
`dx12`) restricts the choice to one API. Only the Vulkan and DX12 backends are compiled; DX12 compiles shaders with
FXC, never with a DXC found on the `PATH` ([ADR 0024](../decisions/0024-gpu-device-surface-and-frame-pacing.md)).

The device asks for the WebGPU default limits, block-compressed textures (`TEXTURE_COMPRESSION_BC`, in which
sprites are packed, [ADR 0041](../decisions/0041-gpu-texture-compression.md)) and drawing into 11- and 10-bit
floats (`RG11B10UFLOAT_RENDERABLE`, the G-buffer's emission, [ADR 0042](../decisions/0042-gbuffer-pass.md)): what
the minimum target supports ([ADR 0011](../decisions/0011-hardware-targets.md)). A GPU without them stops the
renderer at startup with `Error::MissingFeature`. Features ask for more when they need it. Profiled builds also
ask for timestamp queries when the GPU offers them, to time the render passes ([Profiling](#profiling)).

### Surface

| Setting | Value |
|---|---|
| Format | The first sRGB format the surface offers: shaders write linear colors, the hardware encodes them |
| Present mode | VSync on: `Fifo`. Off: `Immediate`, else `Mailbox`, else `Fifo` |
| Frames in flight | 2 (a third would add a frame of input latency) |

| Event | Behavior |
|---|---|
| Window resized | The surface is configured to the new size |
| Window minimized (size zero) | Nothing is configured nor drawn until it has an area again |
| VSync switched | The surface is configured with the new present mode, logged |
| Surface outdated or suboptimal | Configured again (after presenting, for a suboptimal one) |
| Surface lost | Created again for the same window, then configured |
| No image in time, window occluded | The frame is skipped (`render.skipped_frames`) |
| GPU device lost | `render` returns `Error::DeviceLost`; the window closes and `run` returns the error |

### Frame

`Renderer::render(&world)`: checks the device, acquires the surface's image, writes the camera (its
view-projection matrix and its inverse, the screen's right and up directions in the world, and the view's direction
with the depth buffer's units per meter) to a uniform buffer (group 0, binding 0 of every pass that draws the world
or reads it back), copies the textures that became ready, binds the pages of packed sprites whose layers are all
there, copies the frame's sprites, lights and debug lines to the GPU, records the G-buffer's pass
(`render.gbuffer`: clears it, draws the sprites), the light culling's (`render.light_culling`: each tile's lights
from the depth), the lighting's (`render.lighting`: the light buffer from the G-buffer, or the temporal anti-aliasing's image), the
temporal anti-aliasing's (`render.taa`: that image blended with its history into the light buffer, when it is the
method), the bloom's (`render.bloom`: its levels
down then up, unless it is off), the output's (`render.output`: the image from the light buffer and its bloom,
then the lines over it, unless the edge anti-aliasing draws them), the edge anti-aliasing's
(`render.anti_aliasing`: the image smoothed into the surface, then the lines over it, with SMAA or FXAA), the screen
text's when there is any (`render.text`, [Screen text](#screen-text)), then, in profiled builds while it shows, the
profiling overlay's pass (`render.overlay`, [Profiling overlay](#profiling-overlay)),
submits, presents. The G-buffer, the light buffer, the bloom's levels and the anti-aliasing's images are made again when the window's size changes. Waiting `async` calls of wgpu (adapter, device) go through an in-house `block_on`
that parks the thread ([ADR 0022](../decisions/0022-math-gpu-uploads-async-helper.md)).

### Frame capture

With the `dev` feature, `Renderer::capture_next_frame()` copies the next frame presented, as the window shows it,
into a buffer read back without waiting, as the editor's picks are (`readback.rs`'s `ImageLayout`, the rows padded
to the GPU's alignment); `Renderer::take_captured_frame()` gives it a few frames later, once, as an RGBA `Texture`
(alpha opaque, BGRA surfaces turned around), and `Texture::encode_png` writes it. Development builds make the
surface copyable when the backend allows it; otherwise the request is refused with a warning. The
[light test](#light-test) captures with it.

### Profiling

| Name | Kind | Meaning |
|---|---|---|
| `render.acquire` | Zone | Acquiring the frame's image; includes waiting for the display with VSync on |
| `render.submit` | Zone | Recording and submitting the frame's GPU work |
| `render.present` | Zone | Presenting the image |
| `render.sprites.sort` | Zone, in `render.sprites` | Sorting the frame's sprites into draw order: by material |
| `render.sprites.fill` | Zone, in `render.sprites` | Copying them, in draw order, into the list the GPU reads |
| `render.skipped_frames` | Counter | Frames skipped for want of an image |
| `render.sprites` | Counter | Sprites drawn in the frame |
| `render.draw_calls` | Counter | Draw calls of the frame: one per batch of sprites, one for the lighting, one per step of the bloom (2 × levels − 1), one for the output, one per pass of the anti-aliasing (FXAA 1, SMAA 3, TAA 1), one for the debug lines, one for the screen text, one for the profiling overlay |
| `render.lights` | Counter | Point, spot and area lights lighting the frame: those in view, `max_lights` at most |
| `render.light_tiles_full` | Counter | Tiles touched by more lights than they list, in the latest frame the GPU finished |
| `render.lights_per_tile_max` | Counter | The most lights touching a tile, in the latest frame the GPU finished |
| `render.debug_lines` | Counter | Debug line segments drawn in the frame |
| `render.gbuffer` | GPU zone | Time the GPU spent filling the G-buffer with the sprites, measured a few frames late |
| `render.light_culling` | GPU zone | Time the GPU spent listing each tile's lights (a compute pass) |
| `render.lighting` | GPU zone | Time the GPU spent lighting the G-buffer into the light buffer |
| `render.bloom` | GPU zone | Time the GPU spent on the bloom's levels, down then up: one zone from the start of the first step to the end of the last (`GpuTimer::span_pass`) |
| `render.output` | GPU zone | Time the GPU spent making the image from the light buffer and its bloom, and drawing the debug lines unless SMAA or FXAA draws them |
| `render.anti_aliasing` | GPU zone | Time the GPU spent smoothing the image into the surface, and drawing the debug lines: SMAA's three passes as one zone (`GpuTimer::span_pass`) |
| `render.taa` | GPU zone | Time the GPU spent blending the frame's light with its history, with the temporal anti-aliasing |
| `render.text` | GPU zone | Time the GPU spent drawing the screen text, when there is any |
| `render.overlay` | Zone, GPU zone | The profiling overlay, while it shows: recording a frame's profile and laying the overlay out (CPU), drawing it (GPU) |
| `render.gpu_frame_ns` | Counter | GPU time of the latest measured frame, from the start of its first pass to the end of its last |

The presentation systems (`assets.scenes`, `assets.spawn_scenes`, `render.packed_sprites`, `render.sprite_sheets`,
`render.textures`, `render.animate`, `render.sprites`, `render.lights`) and their stage `render.prepare` are zones of the
presentation schedule too ([ecs.md](ecs.md#profiling)).

GPU zones are timed with timestamp queries around each pass, read back a few frames later without waiting, on
GPUs that support them ([profiling.md](profiling.md#gpu-timings), [ADR 0029](../decisions/0029-gpu-pass-timings.md)).
Each new pass of the pipeline asks the timer for its timestamps (`GpuTimer::pass`) and becomes a GPU zone.

### Sprites

Implemented ([issue #35](https://github.com/PolyFacto/Fresnel/issues/35),
[ADR 0026](../decisions/0026-sprite-renderer.md)). An entity with a `Position` (`fresnel_app`,
[app.md](app.md#positions-and-interpolation)) and a `Sprite` is drawn: an image of the world facing the camera.

```rust
let mut textures = Assets::<Texture>::new();
let creatures = textures.load(&content, &VirtualPath::new("sprites/creatures.png")?);
app.world_mut().insert_resource(content);
app.world_mut().insert_resource(textures);
app.world_mut().spawn((
    Position::new(Vec3::new(2.0, 3.0, 0.0)),
    Sprite { region: cell_of(kind), ..Sprite::new(creatures, Vec2::splat(0.6)) },
));
```

| `Sprite` field | Meaning | `Sprite::new(texture, size)` |
|---|---|---|
| `texture` | The `Handle<Texture>` the image is cut from | (given) |
| `region` | The `TextureRegion` drawn: `min` and `max` corners, fractions of the texture from its top-left corner | `TextureRegion::WHOLE` |
| `size` | Width (across the screen) and height (up the screen), meters, whatever the camera's angle | (given) |
| `anchor` | The point of the image at the entity's position, fractions of the size from its bottom-left corner | `Sprite::BOTTOM_CENTER` (0.5, 0): a character's feet |
| `tint` | Multiplies the image's colors, each component from 0 to 1 (clamped beyond) | `Color::WHITE` |
| `emission_nits` | How bright the image glows, in candelas per square meter: it emits its colors, tinted, as bright as this where they are white. For markers that must read in the dark (an aim, a pickup); emission lights nothing around it | 0: no glow |

**Textures** are assets ([assets.md](assets.md#loading), [ADR 0034](../decisions/0034-asset-loading.md)): colors
sRGB-encoded as image files store them, alpha not premultiplied, 1 to 8192 pixels a side (`Error::TextureSize`
otherwise), in the `Assets<Texture>` resource, named by `Handle<Texture>`. The file's first bytes tell its kind.

- **From PNG files**: `Assets::load` reads and decodes them in the background
  ([ADR 0032](../decisions/0032-image-decoding-file-watching-texture-compression.md)). Every color type and bit
  depth becomes RGBA: palettes and grey are expanded, a missing alpha is opaque, 16-bit channels keep their high
  byte. Colors are read as sRGB, the color space of image files and of Blender's color exports. The size is checked
  before the pixels are decoded. A file that is no valid PNG fails with `Error::Image`.
- **From `.ftex` files**, the pages of packed sprites ([ADR 0041](../decisions/0041-gpu-texture-compression.md)):
  their pixels and their mipmaps go to the GPU as they are, block-compressed (BC7, BC4) or not (RG8), without
  decoding. An invalid
  file fails with `Error::Image`, naming the `GpuImageProblem`.
- **In code**: `Texture::from_fn(width, height, |x, y| [r, g, b, a])`, then `Assets::add`.

The presentation system `render.textures` (`update_assets::<Texture>`) collects the textures loaded in the
background each frame; the renderer copies each texture that became ready to the GPU before drawing. **While a
texture loads, its sprites are not drawn. Once it failed, they show a magenta and black checkerboard** (64 px,
8 px squares, sampled without blending so the squares stay sharp): missing art shows at once. Sampling blends the
four nearest pixels and stretches the edges: at the edge of what a sprite covers, the colors of the transparent
pixels beside it blend into the last pixels shown, so give them the color of the edge.

**Hot reload** (`dev` feature, [assets.md](assets.md#hot-reload)): a texture whose file changes is copied again to
the GPU, into a new texture under the same handle, once reloaded: its sprites show the new image from the next
frame, whatever its new size. A failed reload leaves the previous image; a texture that had failed replaces the
checkerboard.

**Each frame**, the presentation system `render.sprites` (stage `render.prepare`, added by the windowed runner
after the game's stages) prepares the sprites on every core, then the renderer copies them to the GPU and draws
them:

1. **Gather** (`par_map_into`): each sprite at its interpolated position, `previous + (current - previous) ×
   interpolation`: motion is smooth at any frame rate, a tick behind the simulation at most.
2. **Sort** (`JobSystem::parallel_sort`) by material: plain sprites first, by texture, then packed sprites, by
   page; then by entity, so that which of two sprites at the same depth shows never changes between frames (a
   top-down view puts everything on the ground at one depth). The depth buffer decides what shows in front:
   sprites need no order along the view.
3. **Fill** (`parallel_for_mut`) the list the GPU reads, in that order: one 64-byte instance per sprite, a cache
   line (its tint in 16 bits per component, its emission's brightness).
4. **Batch**: consecutive sprites sharing a material make one draw call of instanced quads.

Draw calls are therefore one per texture of plain sprites and one per page of packed sprites, however many sprites
share them (the sprite demo: 5,000 creatures on one atlas among 16 pillars of another texture and 4 signposts,
3 draw calls of sprites).

The buffers (gathered sprites, order, instances, batches, the GPU's instance buffer) are kept from frame to
frame: once they fit the busiest frame, nothing is allocated. The instance buffer starts at 1,024 sprites and
doubles when outgrown; beyond the GPU's largest buffer (256 MiB at the minimum limits, about 4.8 million
sprites), the nearest sprites are left out with a warning. A sprite whose texture handle came from another
`Assets<Texture>` resource is not drawn, with a warning.

Sprites fill the [G-buffer](#g-buffer): opaque, their coverage tested against one half, each pixel depth-tested.

Cost of the preparation: [performance.md](../performance.md#sprite-preparation).

### Animated sprites

Implemented ([issue #60](https://github.com/PolyFacto/Fresnel/issues/60),
[ADR 0039](../decisions/0039-animated-sprites.md)). An entity with a `Position` and an `AnimatedSprite` is drawn
from a sprite rendered in Blender and packed into atlases ([asset-pipeline.md](../asset-pipeline.md#packed-sprites)):
the frame of its animation at its time, from the rendered direction nearest the one it faces.

```rust
let mut sprites = Assets::<PackedSprite>::new();
let hero = sprites.load(&content, &VirtualPath::new("sprites/hero/sprite.ron")?);
world.insert_resource(sprites);
world.insert_resource(content);
world.insert_resource(ProjectSettings::load("project.ron")?);   // the sprites' pixels per meter
world.spawn((Position::new(at), AnimatedSprite::new(hero, "idle")));

// Later, in a presentation system, as the character moves:
sprite.play("walk");    // from its start, unless it is playing already
sprite.face(stride);    // a direction of the ground
```

| `AnimatedSprite` field | Meaning | `AnimatedSprite::new(sprite, animation)` |
|---|---|---|
| `sprite` | The `Handle<PackedSprite>`, loaded from its description, `sprite.ron` | (given) |
| `animation` | The name of the animation played (Blender's action) | (given) |
| `time_secs` | Seconds since the animation started: the renderer advances it each frame, looping | 0 |
| `heading` | The direction the entity faces, radians, like the camera's yaw: 0 faces +Y, π/2 faces +X | 0 |
| `tint` | Multiplies the image's colors, each component from 0 to 1 (clamped beyond) | `Color::WHITE` |
| `emission_nits` | How bright the image glows, in candelas per square meter: it emits its colors, tinted, as bright as this where they are white. For markers that must read in the dark (an aim, a pickup); emission lights nothing around it | 0: no glow |

Scene files write `Sprite` and `AnimatedSprite` with assets by path and the heading in degrees
([scenes.md](scenes.md#the-engines-components)).

- **Loading**: `Assets<PackedSprite>` reads and checks the description in the background
  ([assets.md](assets.md#loading)); once it is ready, the presentation system `render.sprite_sheets` loads every
  layer of its pages (`<layer>_<page>.ftex`, next to the description, in the formats they were packed in,
  [asset-pipeline.md](../asset-pipeline.md#gpu-compression)) as textures, and turns each frame into the sprite it
  shows, once: its page, its region of the page, its size (pixels ÷ the project's `pixels_per_meter`), its
  anchor, its depth range. The renderer binds the six layers of a page together once they are all on the GPU.
- **Mipmaps**: each page has three levels, made by the packer ([asset-pipeline.md](../asset-pipeline.md#mipmaps),
  [ADR 0048](../decisions/0048-sprite-mipmaps.md)). The G-buffer pass reads every layer with trilinear filtering:
  the two levels nearest to the sprite's size on screen, blended, then biased by the `MipmapBias` resource (0 by
  default, chosen by eye with the camera moving; below 0 sharper, above 0 steadier; −16 reads the full size alone).
  At the default zoom, sprites are drawn at about 1.3 texels per pixel at 1080p: between the full size and the
  half, which steadies their fine detail as the camera moves.
- **Time**: the presentation system `render.animate` advances `time_secs` by the frame's duration, on every
  core, looping over the animation: animations play smoothly at any frame rate. Every animation loops.
- **Frame and direction**: the frame shown is `⌊time × frames per second⌋`, wrapped over the animation's frames;
  the direction is the nearest of the `N` rendered, direction `d` facing `d × 360° / N`. Sprites are rendered at the
  project's camera angle, so the heading is taken in the world: it is the heading relative to the camera, as long
  as the camera keeps the project's angle (the only one the sprites are right at).
- **Turned pieces**: an entity with a `Turn` (`fresnel_app`, 0 to 3 quarter turns counterclockwise) is seen from
  the direction its model's front then faces, 180° − 90° × turns, its own heading ignored: `Turn(0)` shows it as
  it was modeled, facing −Y, and its collision turns the same way
  ([ADR 0057](../decisions/0057-collision-file-and-turned-pieces.md)). Its sprite needs a count of directions
  that is a multiple of 4; another count shows the nearest, with a warning at most every 5 s.
- **Drawing**: `render.sprites` gathers animated sprites with the others, as the sprite of their frame, tinted:
  they are sorted, batched and interpolated the same way ([Sprites](#sprites)), a draw call per page. The anchor
  (a character's feet, the model's origin in Blender) stands on the entity's position. Frames where nothing shows
  are left out. They fill the G-buffer with every layer, each pixel at its own depth ([G-buffer](#g-buffer)).
- **Mistakes**: a description that fails its checks fails to load, with the problem logged, and its sprites are
  not drawn; while it or a layer of its pages loads, nothing is drawn; a page a layer of which failed shows the
  checkerboard; an
  animation the sprite lacks is reported (at most every 5 s: `` `sprites/hero/sprite.ron` has no animation `fly`:
  playing `idle` ``) and its first animation plays. A packed sprite added in code has no pages: it is not drawn,
  with a warning.
- **Hot reload** (`dev` feature): a re-exported sprite reloads its description and every layer of its pages,
  under the same handles: every entity showing it changes in the next frames. A page added by the new description
  is loaded.
- **Static sprites**: a model without animation (a pillar, a crate) is rendered as one animation of one frame,
  `PackedSprite::STATIC_ANIMATION`, and drawn the same way: `AnimatedSprite::new(pillar,
  PackedSprite::STATIC_ANIMATION)`, its heading choosing the direction it is seen from.

Cost: [performance.md](../performance.md#animated-sprites).

### Showing through

Implemented ([issue #164](https://github.com/PolyFacto/Fresnel/issues/164),
[ADR 0076](../decisions/0076-silhouettes-of-what-shows-through.md)). What the player must always see (the ball, a
character) shows through what hides it: an entity with a `ShowsThrough` component has its sprite or animated sprite
drawn, where a sprite in front covers it (a tree, a lantern post, a rail), as a **silhouette** over the frame: its
color at 35 % over the hidden part, an outline 2 pixels wide around it at full color, nothing where it shows.

```rust
// The ball: a warm white silhouette where the tree hides it.
world.spawn((Position::new(tee), ball_sprite, ShowsThrough::new(Color::new(1.0, 0.92, 0.8))));
```

- **The color** (`color`, linear, 0 to 1) is shown as it is: neither lit, exposed, tonemapped nor smoothed, so that it
  reads in the dark. Scene files write `ShowsThrough: (color: ...)`, white left out; scripts `ShowsThrough[ball].color`.
- **The mask** (`render.silhouettes.mask`, `shows_through_pass.rs`, `shows_through_mask.wgsl`): after the G-buffer,
  the frame's sprites drawn again through a layer of sprites (`sprite_layer.rs`), each with the color the sprite list
  gathered for it (`render.sprites`, 4 bytes a sprite), the others collapsed to a point. A pixel is hidden where the
  sprite lies more than 5 mm behind what the G-buffer's depth shows. Drawn without the jitter, the silhouette stays
  still where the picture settles; a packed sprite's depth is compared where the jittered G-buffer sampled it, so that
  a sprite is never hidden by itself. `Rgba8Unorm`, 8 MB at 1080p, made the first frame something shows through.
- **The silhouettes** (`render.silhouettes`, `mask_overlay.rs`, `shows_through.wgsl`): blended over the frame's image
  after the anti-aliasing and the debug lines, under the screen text and the profiling overlay, within a scissor around
  the sprites showing through, grown by the outline.
- **Nothing runs** in a frame where no entity shows through, nor where none shows on the screen.
- The edge where what hides a sprite meets its visible part follows the jittered G-buffer: it may move by a pixel from
  frame to frame. What hides it does not fade ([ADR 0076](../decisions/0076-silhouettes-of-what-shows-through.md)).

Cost: [performance.md](../performance.md#showing-through-164-december-2026).

### Decals

Implemented ([issue #102](https://github.com/PolyFacto/Fresnel/issues/102),
[ADR 0081](../decisions/0081-deferred-decals.md)). A mark laid on the world (a scorch, a crack, a puddle, a magic
circle) is an entity with a `Position`, the center of a box, and a `Decal`: the box projects the decal's image along
its aim onto the sprites under it, after they filled the G-buffer. The mark wraps over the floor's flags and up a
wall, and the lighting, the shadows, the fog and the bloom see it as the surface.

```rust
// A scorch mark at the foot of a wall standing towards +Y: aimed at it, 45° down, it covers the floor and climbs
// the wall; gone after 20 seconds, fading out over the last 2.
let mark = Decal {
    lifetime_secs: Some(20.0),
    fade_out_secs: 2.0,
    emission_nits: 60.0,
    ..Decal::new(scorch).aimed(0.0, -45_f32.to_radians())
};
world.spawn((Position::new(Vec3::new(3.0, 1.5, 0.0)), mark));
```

- **The image** is a packed sprite rendered from straight above (pack setting `decal: true`,
  [asset-pipeline.md](../asset-pipeline.md#decals)). It is drawn by `Decal` only: an `AnimatedSprite` showing it,
  or a `Decal` showing a sprite that is not a decal's image, draws nothing, with a warning. The box is as wide and
  long as the image in meters times `scale`, and `depth_m` deep along its aim (1 m by default), half before its
  center, half beyond.
- **The aim** (`aim_heading`, `aim_elevation`, radians; `_deg` in scene files, where durations end in `_s`) works as a spot light's: straight
  down by default, the image's top towards the heading. Aimed level, the image stands upright. Aimed at 45° towards
  a wall from its foot, a box covers both the floor and the wall, each stretched by √2 one way.
- **What it changes** (`decal_pass.rs`, `decals.wgsl`): each pixel the box covers reads the G-buffer's depth there,
  rebuilds the world position and brings it into the box's space; outside the box, nothing. Inside, it samples the
  image's layers:
  - the base color and the ORM are blended towards the decal's by its coverage, and the thickness in the ORM's
    alpha is never written;
  - the emission is added, the layer times `emission_nits`;
  - the relief is laid over the surface's normal: `normalize(mix(surface, decal, coverage))`, the decal's normal
    turned into the world by a frame on the surface; a decal packed with `flattens: true` (still water) stands
    on the box's own axes instead, and replaces the surface's relief where it covers
    ([asset-pipeline.md](../asset-pipeline.md#decals)). The surface's normal comes from a copy of the normal and
    motion target (`Rgba16Float`, 8 bytes a pixel, 17 MB at 1080p), made in the frames drawing a decal and kept
    from the first. The motion is never written: a decal moves with the surface under it.
  
  It writes neither depth nor thickness: a decal changes how a shape looks, never the shape.
- **The coverage** is the image's alpha (graded, not cut at one half as sprites'), times `opacity`, the layer's
  weight (`layers`: `albedo`, `normal`, `orm`, from 0 to 1), the decal's fade, and two fades of the pass. Surfaces
  turning from 70° to 85° away from the aim fade out, and those facing away take nothing: no streaks on walls
  parallel to a mark laid flat. The last fifth of the box's depth fades out on each side: no hard cut where the
  floor steps out of the box.
- **The stencil**: the G-buffer pass writes 1 under sprites taking decals, 2 under the others, and the decal pass
  draws only where it reads 1. Which packed sprites take decals is their pack setting `decals`: left out, static
  models take them and models rendered with animations (characters) refuse them. Plain sprites always refuse them.
  Each page of a sprite sheet holds the value, and the pass sets the reference as batches change.
- **The mip level** of each pixel comes from the box's size on the screen against its page's texels, offset by
  `MipmapBias`: decals steady as sprites, with the same bias.
- **Life and limit** (`render.age_decals`, simulation): a decal with a `lifetime_secs` lives that long, fades out
  over `fade_out_secs`, then its entity is removed; it fades in over `fade_in_secs` once placed. The resource
  `DecalLimit` (256 by default) caps the decals with a lifetime: beyond it, the oldest start fading out at once. A
  decal without a lifetime (a magic circle laid in a scene) is neither counted nor removed. Everything counts in
  ticks; the presentation interpolates the fades between them.
- **Each frame** (`render.decals`, presentation, `decal_list.rs`): every decal whose image is loaded, oldest first,
  goes into an instance buffer (80 bytes a decal: the box, the frame's place in its page, the layers' weights and
  the emission); consecutive decals sharing a page draw in one call of instanced boxes. The GPU clips what lies
  outside the view. The newest shows on top where two overlap; where both bring relief, the newest's wins.
- **At Low** (`RenderQuality::decal_relief`: false), decals keep their color, roughness, metallic, ambient
  occlusion and glow, without their relief, and no copy of the normals is made. The decals drawn stay the game's at
  every preset.
- **In scenes and scripts**: scene files write `Decal: (sprite: "sprites/scorch/sprite.ron", ...)`, their default
  fields left out. Scripts reach `Decal[entity]`: `sprite` as the image's path (writing one loads it),
  `aim_heading`, `aim_elevation`, `scale`, `depth_m`, `opacity`, `albedo_weight`, `normal_weight`, `orm_weight`,
  `emission_nits`, `fade_in_secs`, `lifetime_secs` (`nil` for none) and `fade_out_secs`.
- **Profiling**: the counter `render.decals`, the decals drawn; the GPU zone `render.decals`, the copy and the pass;
  `render.decals.refusing` in the `Decals` debug view.

The demo `decals` lays scorch marks under the cursor ([Verification](#verification)); cost:
[performance.md](../performance.md#decals-102-december-2026).

### Profiling overlay

With the `profiling` feature, the renderer draws the profiling overlay over the frame while it shows: F3 in the
windowed runner ([profiling.md](profiling.md#overlay), [ADR 0031](../decisions/0031-profiling-overlay.md)).

| `Renderer` method | Called by the runner |
|---|---|
| `toggle_profiling_overlay()` | When F3 is pressed |
| `record_frame_profile(profile, frame)` | After collecting each frame's profile, with the frame's duration |

- **Font**: printable ASCII, 5×7 pixels and a descender row, embedded (`hud/font.rs`), in a 96×63 atlas with a
  solid and a translucent cell for rectangles and the panel.
- **Drawing**: through the engine's HUD (`hud.rs`, shared with the [screen text](#screen-text)): quads in the
  window's pixels, from its top-left corner, through the sprite shader (blended, its `fragment_blended`) and a second
  view (`GpuView::screen`), in one instanced draw call, in its own pass (`render.overlay`) loading the frame's image.
  The atlas is sampled at the nearest pixel and drawn at a whole number of window pixels per font pixel.
- **Buffers**: the quads (a few thousand) go to a growing vertex buffer kept from frame to frame, like the sprites.
- **Rendering settings**: under the graph, the quality in use, its preset or `Custom` then each effect
  (`Quality: High (TAA, bloom 1/2, lights 4096/256)`, [Quality presets](#quality-presets)), to compare them in a
  demo; the shadows' (`Shadows: 1/2, 16 steps, 4 lights`) and the volumetric fog's (`Volumetric fog: 160×90×64`, or
  `off`); then the view shown (`View: Picture`, or the [debug view](#debug-view) F4 chose).
- **Volumes**: below the settings, the reference point the volumes were weighed at, then each volume weighing
  something there, in the order they apply (eight at most, then how many more): its first tag (or its entity), its
  shape and its weight ([volumes.md](volumes.md#debugging)).

### Screen text

Until the game UI exists, games write text over the frame with the `ScreenText` resource
([ADR 0064](../decisions/0064-screen-text-before-the-game-ui.md)), in every build: the profiling overlay's font and
drawing (the HUD), in a pass of its own (`render.text`), after the debug lines, under the overlay. A presentation
system clears it and writes its blocks each frame, `format_args!` formatting them in place without allocating:

```rust
text.clear();
let score = TextPlacement { anchor: Vec2::ZERO, margin: 4.0, size: 3 };
text.write(format_args!("Strokes {strokes}"), score, Color::WHITE);
```

- **Placement**: `anchor` is both the point of the window, from (0, 0), its top-left corner, to (1, 1), its
  bottom-right, and the point of the block standing there; lines (cut at `\n`) are aligned in the block the same
  way. `margin` keeps the block that many font pixels from the edges; `size` multiplies the overlay's scale (one window
  pixel per font pixel under 800 pixels high, then one more every 400).
- **Limits**: printable ASCII only (other characters show as `?`), one font, no layout nor localization. Scripts never
  write it: game text is the game's Rust, from the values its scripts keep, until `fresnel_ui`.

### Debug lines

The `DebugLines` resource holds segments of the world (`push(start, end, color)`), drawn every frame until
`clear`ed: a system drawing moving things clears them first. They are one pixel wide whatever the zoom, flat
colored, and drawn over everything (no depth test). Uses: grids and axes in demos, physics shapes, editor gizmos.

The segments go to a GPU vertex buffer each frame (24 bytes per end). It starts at 2048 ends and doubles when
the segments outgrow it; beyond the GPU's largest buffer (256 MiB at the minimum limits, about 5 million
segments), the last segments are left out with a warning. Sprites, lines and the editor's UI share this growing buffer
(`frame_buffer.rs`), as vertices or indices.

### Editor UI

The editor's interface (egui, [ADR 0065](../decisions/0065-editor-architecture.md)) is drawn by the renderer, in
types of its own, so that `fresnel_render` knows nothing of egui. Each frame, the editor fills a `UiFrame` and calls
`Renderer::render_ui(world, scene, &selection, &ui)` instead of `render(world)`:

- **The UI**: triangles of `UiVertex` (position in points, texture coordinates, an sRGB-encoded premultiplied
  color), each mesh with its clip rectangle and texture (`UiTexture::Image(id)`, `UiTexture::Scene`, or
  `UiTexture::Texture(handle)`, a texture of the world's `Assets<Texture>` such as a sprite's albedo shown as a
  thumbnail, its straight alpha premultiplied by the shader, not drawn while it loads); and the
  texture changes since the last frame (`set_texture`, whole or a part, `free_texture`), in RGBA8 sRGB with a
  `UiFilter`. Colors are blended in sRGB, premultiplied, as egui expects; on an sRGB surface the shader decodes
  the result first.
- **The scene** (`Option<ScenePanel>`: a camera and a size in pixels): drawn by the whole pipeline into an image of
  that size (`render.ui.scene`, remade when the size changes), which the UI samples as `UiTexture::Scene`, without
  filtering. The world's `Camera` is not read: the editor's camera is its own.
- **The pass** (`render.ui`): clears the surface black, then draws the meshes with a scissor per clip rectangle.
  Vertices and indices grow like the other buffers; beyond the largest buffer, the UI is not drawn that frame, with
  a warning. It is created on the first `render_ui`: a game never builds it.

- **The selection** (`SceneSelection`: the entities to outline, an area of the scene to pick,
  [ADR 0066](../decisions/0066-editor-selection-and-picking.md)), drawn with the sprites again, without the jitter,
  each sprite's entity from the sprite list's draw order (`SpriteList::entity_indices`), read by `instance_index`
  from a storage buffer (`picking_ids.wgsl`, `sprite_layer.rs`). While something is selected, the
  **selection mask** (`render.picking.mask`, `R8Uint`, no depth test) marks every pixel a selected entity's sprite
  covers (a bit per entity index in a storage buffer), and the **outline** (`render.picking.outline`,
  `picking_outline.wgsl`, `mask_overlay.rs`) blends an orange edge, 2 pixels wide, over the scene's image around it. On the frame of a
  pick, the **id layer** (`render.picking.ids`, `R32Uint`) keeps at each pixel the index of the entity shown there
  plus one (0: none), with the sprite shader's coverage test and per-pixel depth against a depth buffer of its own;
  the **pick** copies its area into a buffer mapped once the frame is done; `Renderer::take_picked` gives the
  entities found, sorted, a few frames later, once. One pick is on its way at a time. All of it is created on the
  first `render_ui`.
- **The grid** (`SceneSelection::grid`, a `SceneGrid`: the plane's height and a cell's side,
  [ADR 0077](../decisions/0077-editor-grid-drawn-by-the-renderer.md)), blended over the scene's image after the debug
  lines, before the silhouettes and the outline (`render.grid`, `grid_pass.rs`, `grid.wgsl`): one triangle covering
  the image, each pixel's ray meeting the plane, without the jitter. Lines between the cells (half a cell from their
  centers), white at 4 %, every 10 cells at 10 %, every 100; each level fading out from 24 pixels apart down to 6;
  one pixel wide, smoothed from the derivatives of the plane's coordinates. The world's axes, X red and Y green,
  2 pixels wide. Where the G-buffer's depth shows a surface more than 1 cm in front of the plane, compared where the
  jittered G-buffer sampled, the grid shows at 30 %. Made on the first frame asking for it; 0.03 ms for a scene view
  of about 1080p's area.

`render_ui` shares everything else with `render`: profiling zones, timestamp queries, presentation.

### Shaders

WGSL ([ADR 0025](../decisions/0025-wgsl-shaders.md)), in `crates/fresnel_render/src/shaders/`, embedded in the
binary. Each one has a unit test validating it with naga, so a broken shader fails CI without a GPU. Shaders
that draw the world start with `view.wgsl`, the declaration of the camera's uniform, followed by the shared files
they use, joined at compile time (`with_view!`).

| Shader | Draws |
|---|---|
| `view.wgsl` | Nothing: the camera's uniform (`View`: the frame's matrices, jittered, the previous frame's, the jitter), where a pixel of given depth stands in the world, and where a point shows without the jitter, shared |
| `octahedral.wgsl` | Nothing: the octahedral mapping of normals, shared by the sprites and the passes reading the G-buffer |
| `screen_triangle.wgsl` | The triangle covering the screen: the vertex shader of the lighting, the bloom, the output and the anti-aliasing (`screen_pass.rs`) |
| `gbuffer.wgsl` | Nothing: the G-buffer's textures (group 1) and how a pixel's surface and motion are read from them, shared by the lighting, the output and the temporal anti-aliasing |
| `sprites.wgsl` | Sprites: instanced quads facing the camera, textured, tinted, into the G-buffer (`fragment_plain`, `fragment_packed`); the profiling overlay's quads, alpha blended (`fragment_blended`); where a quad's corners go (`sprite_vertex`) and where they go without the jitter (`steady_clip`), shared with the editor's id layer and the mask of what shows through |
| `light_tiles.wgsl` | Nothing: the lights' records and shapes, the lighting's settings and the tiles' lists, shared by the culling, the lighting and the output |
| `light_culling.wgsl` | Nothing: a compute shader listing each tile's lights ([Light culling](#light-culling)) |
| `lighting.wgsl` | The light buffer: each pixel of the G-buffer lit ([Lighting pass](#lighting-pass)) |
| `tonemapping.wgsl` | Nothing: the tonemappers, AgX and ACES filmic, used by the output |
| `filters.wgsl` | Nothing: the luminance of a linear color and the tent filter, shared by the bloom, the output, FXAA and the temporal anti-aliasing |
| `dither.wgsl` | Nothing: sRGB encoding and decoding, and the dithering into the surface, shared by the output, FXAA, SMAA and the editor's UI |
| `bloom.wgsl` | The bloom's levels: each step down (`downsample_first`, `downsample_first_quarter`, `downsample_next`) and up (`upsample`) ([Bloom](#bloom)) |
| `output.wgsl` | The frame's image: the light buffer blended with its bloom, tonemapped, or for the debug view the lights per tile, a layer of the G-buffer or the bloom alone; dithered into the surface (`fragment_main`), or sRGB-encoded for the anti-aliasing (`fragment_encoded`) |
| `taa.wgsl` | The frame's light blended with its history into the light buffer and the next history ([Temporal anti-aliasing](#temporal-anti-aliasing)) |
| `fxaa.wgsl` | The image smoothed by FXAA into the surface, dithered ([Anti-aliasing](#anti-aliasing)) |
| `smaa.wgsl` | SMAA's three passes: the edges (`detect_edges`), their blending weights (`blending_weights`), the image blended into the surface, dithered (`blend_neighborhood`) |
| `debug_lines.wgsl` | `DebugLines`: segments through the camera, flat colored |
| `picking_ids.wgsl` | The editor's picking layers: the sprites again, without the jitter (`vertex_ids`); the id layer, each pixel the entity shown there (`fragment_ids_plain`, `fragment_ids_packed`); the selection mask (`fragment_mask_plain`, `fragment_mask_packed`) ([Editor UI](#editor-ui)) |
| `picking_outline.wgsl` | The outline of the editor's selection, blended over the scene's image around the selection mask ([Editor UI](#editor-ui)) |
| `grid.wgsl` | The editor's grid, blended over the scene's image: the lines between the cells of a plane, by levels, the world's axes, faint behind what stands in front ([Editor UI](#editor-ui)) |
| `shows_through_mask.wgsl` | The mask of what shows through: the sprites showing through again, without the jitter, each pixel their color and whether it is hidden; the others collapsed (`vertex_mask`, `fragment_mask_plain`, `fragment_mask_packed`) ([Showing through](#showing-through)) |
| `shows_through.wgsl` | The silhouettes of what shows through, blended over the frame from the mask: the fill over the hidden part, the outline around it ([Showing through](#showing-through)) |
| `ui.wgsl` | The editor's UI: textured triangles in points, premultiplied, decoded for an sRGB surface (`fragment_main`) or kept encoded (`fragment_encoded`) ([Editor UI](#editor-ui)) |

### Verification

Unit tests cover the GPU ranking, the conversion of GPU timestamps into GPU zones, the profiling overlay (the font:
a glyph of its own for every printable character, drawn from the top left, `?` for the others; text placement and
scale per window height; the history's current, average and worst times and frames per second; the CPU time
without waits, from real profiles; averages per frame since the last refresh and the costliest zones first; the
graph's steps; the panel holding everything; the window-pixel view), the backend variable, the present mode and format choices, `block_on`, the
shaders' validity, the sprites' preparation (a draw call per texture whatever the depths, plain materials
before packed ones, 5,000 sprites on four workers in a draw call per texture, the order of sprites sharing a
texture kept when the world changes, interpolation between ticks, the motion since the previous frame, what
reaches the GPU, their glow included, plain sprites flat,
sprites without a position left out), animated sprites (the frame following the time and looping, before the
start too; the direction nearest the heading, whatever the turns; a frame's page, region, size, anchor and depth
range; empty frames and frames without a page left out; a page listed once; playing, facing and looping; and
from files on disk: a packed sprite drawn on its anchor with its page and depth range, every layer of its page
loaded, the frame and direction following time and heading, a missing animation playing the first, a failed
description drawing nothing, a re-exported description showing its new frames), the G-buffer (its targets
within what every GPU draws into at once, 24 bytes per pixel), a page ready once its six layers are and failed
with any, the debug views' cycle and their names, lighting (lumens spread over the sphere into candelas, the directional light's
direction from its heading and elevation, the default ambient light showing base colors as they are at the default
exposure, each exposure step halving the brightness, point lights interpolated between ticks, left out without a
position, sorted brightest first then by entity, ten thousand listed, one directional and one ambient light used
whatever their number, the ambient light by place (the scene's light applying under every volume whatever their
priorities, a volume's standing over it by its weight and changing only what it names, the volumes the camera
cannot show left out, the buffer's and the shader's layouts, and the shader's blend at points all around volumes of
every shape against the Rust), lights in lux on the GPU, the light buffer's 4 bytes per pixel, the lighting shader's and
its buffers' layouts), light culling (spheres reaching into the view kept, the tiles covering the screen, a
workgroup per tile within WebGPU's limits, the default lists fitting a storage binding up to 8K and oversized ones
shortened, the culling shader valid), tonemapping (the tonemappers numbered as the shader reads them, the output
shader valid with its settings' layout), the quality presets (each recognized as itself, the default being High and
each effect's default, the light limits growing from Low to Ultra and every preset's tile lists fitting a storage
binding up to 8K, one effect changed making a custom profile, the description fitting the overlay's line, a profile
read back as written from RON and the options it lacks taking their default), the anti-aliasing (the FXAA, SMAA and TAA shaders valid, the TAA's settings' layout, its
jitter within the pixel, centered and never repeating within its sequence, a pixel of jitter moving clip space by a
pixel, the Halton sequence, SMAA's lookup
textures holding every texel and matching the sizes its shader reads), the bloom (its shader valid; the levels halving from half the screen,
the coarsest the same share of the screen at every resolution, a quarter resolution starting one level further and
reaching as far, at least one level and at most what the size allows; the debug views numbered as the shader reads
them), the lights and the emission's
brightness in scene files, the depth buffer's units per meter along the view under every angle, textures (pixel order, sizes; PNG decoding of every color type, 16-bit channels, palettes with
transparency, images too large, invalid and truncated files), the growing buffer's limits, the editor's grid (its shader valid, its uniform's layout), frame captures (the surfaces' formats read, BGRA turned to RGBA, alpha opaque), PNG files written and read back the same, the editor's picking (its shaders valid, the id layer's values, picks kept within the scene, rows read back without their padding, selected entities as bits), the editor's UI (its shader valid, its vertex layout as the shader reads it, clip rectangles to pixels, empty meshes left out, texture changes kept in order, partial updates fitting their texture), and the camera: the target exactly at the center under every
angle and window shape, panning by fractions of a pixel, the presets' properties (2:1 squares in dimetric, equal axes in true
isometric, axis directions in top-down and side views), the round trips screen →
ground → screen and ground → screen → ground under every angle and window shape (16:9, 16:10, 21:9, 4:3, a
narrow strip), the 16:9 area always visible, the same world at every resolution, zoom, and the project's angle
(the default camera is the default project's, 2:1 dimetric). CI runners have no
GPU: the demos cover the rest, on Windows through Vulkan and DX12, and on Linux through Vulkan.

- `cargo run -p fresnel_platform --example window`: device, surface, VSync, resizing.
- `cargo run -p fresnel_platform --example sprites --features profiling --release [-- <creatures> [<max FPS>]]`:
  5,000 creatures (by default) wandering an arena among 16 stone pillars, the camera drifting slowly around it;
  logs the frames per second, sprites, draw calls, the main thread's CPU zones and the GPU passes every 2 s. Its
  textures are PNG files of `examples/sprites/content`, loaded in the background (the log sums up how long it
  took); the four signposts at the arena's corners name a missing image on purpose and must show the magenta and
  black checkerboard, with an error logged. With `--features profiling,dev`, images reload while it runs: a saved
  `pillar.png` changes the pillars, a `signpost.png` copied next to it replaces the checkerboard, and an invalid
  file logs an error and leaves the previous image. Motion must be smooth at any frame rate (try a
  limit of 30, 144, and above the display's refresh rate), nearer sprites must cover farther ones, with hard
  edges, and the pillars must not shimmer as the camera drifts. The camera's angle comes from `examples/sprites/project.ron`
  (shared with `sprite_stress`): a `camera_elevation_deg` of 60 shows the arena steeply from above, a misspelled
  setting stops the demo with the file and line.
- `cargo run -p fresnel_platform --example sprite_stress --features profiling --release [-- <enemies>] [--measure]`:
  the horde of the simulation's stress scene (10,000 enemies by default) drawn as sprites, VSync off. Keys 1 to 5
  replace it with 1,000 to 200,000 enemies, V switches VSync, C switches the camera between the whole arena and
  close behind the hero, M (or `--measure`) measures 10,000, 50,000 and 100,000 enemies and logs the figures (M
  again only logs where the series stands)
  ([performance.md](../performance.md#sprite-stress-demo)). The horde must move smoothly close behind the hero at
  any frame rate, and the hero's aura must clear the enemies it touches.
- Profiling overlay: any of these demos with `--features profiling`, then F3. The panel must be sharp and readable
  at 1280×800 and in fullscreen at every resolution (4K included), its graph must move every frame and its figures
  twice per second; F3 again hides it.
- `cargo run -p fresnel_platform --example animated_sprite --features dev [-- <content directory>]`: the test
  model of the Blender render script ([asset-pipeline.md](../asset-pipeline.md#rendering-sprites-from-blender))
  walking under the player's control (W A S D, Z Q S D, the arrows, the left stick), among eight idle copies in a
  ring, each facing one of the rendered directions. Render and pack the model first, from the workspace's root
  (commands at the top of `examples/animated_sprite/main.rs`): it is read from `target/animated_sprite/content`.
  The model must walk while a direction is held and stand idle otherwise, facing where it walks in all eight
  directions; going round the ring, the copies must turn one step at a time; rendering and packing the model
  again while the demo runs must change every copy on screen.
- `cargo run -p fresnel_platform --example test_scene --features dev [-- <content directory>]`: the props of the
  test scene ([asset-pipeline.md](../asset-pipeline.md#the-test-scene)) set out as a small hall, lit: a 12 m
  floor of 36 ground tiles, four pillars, two braziers, the metal ball, barrels turned to several directions, and
  the test model walking back and forth through a pillar; a sun turning around the hall once every 40 s, the sky's
  and ground's ambient light, a fire's light over each brazier, and a 100 W bulb 1.2 m above the ground under the
  cursor. L changes the time of day (dusk, night, day; logged with the exposure), the up and down arrows the
  exposure by half a step, T the tonemapper (AgX or ACES filmic, logged), B the bloom's intensity (0.02, 0.04,
  0.08, 0.16, then off; logged), R its resolution (half or a quarter of the screen's), A the anti-aliasing (TAA,
off, FXAA, SMAA; logged, and shown by F3's overlay among the quality with `--features dev,profiling`), C drifts the camera slowly around
the hall or stops it. Build, render and pack the props first (commands at the top of
  `examples/test_scene/main.rs`): they are read from `target/test_scene/content`. Polished metal must shine (the
  ball reflecting the sky above, the ground below, and a highlight for each light), rough stone not; the fires must
  glow, their cores rolling off to white while their edges keep their color, a soft glow around them and around the
  model's eyes, which must not flicker as it walks (nor the ball's highlights as the cursor's light moves); the
  darks must show no bands; the cursor's light must light what it passes over and fade out at its range; nothing must go black where
  only the ambient light falls; by day, the fires' light must vanish. The floor must show no seam between its
  tiles, every prop must stand on it whole, and the model must be cut by the pillar it crosses pixel by pixel;
  rendering and packing a prop again while the demo runs must change it on screen. F4 must show the light alone,
  the lights per tile (blue tiles around the braziers' and the cursor's lights), then each layer of the G-buffer in
  turn ([Debug view](#debug-view)): smooth normals (the pillars' flutes, the
  ball), the depth growing darker away from the camera with straight contour lines across the floor, the ball
  polished and metallic, the hoops of the barrels metallic, ambient occlusion in the flutes and under the props,
  the braziers' flames alone glowing, then the bloom alone, centered on what glows. Sprites' silhouettes must be
smooth with SMAA and FXAA, the inside of sprites as sharp with SMAA as off; the drifting camera must move smoothly,
the fine detail inside sprites steadier than rendered at the packed size, their edges without colored fringe; with
TAA (the default), the fine detail and the ball's highlight steady, nothing trailing behind the walking model, its
changing frames or the cursor's light ([Temporal anti-aliasing](#temporal-anti-aliasing)). M goes through the mipmap biases (0,
0.25, 0.5, −0.5, −0.25, then the full size alone, as without mipmaps), to compare them with the camera drifting;
only the highlights of polished metal still shimmer ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)).
- `cargo run -p fresnel_platform --example light_test --release --features dev,profiling [-- <content directory>]
  [--capture-all]`: the [light test](#light-test). Each light alone must read as in Blender's reference
  (`fresnel_tools light-reference`), apart from the differences listed there. Build, render and pack the test
  scene's props, the wall and the test model first (commands at the top of `examples/light_test/main.rs`).
- `cargo run -p fresnel_platform --example light_stress --release --features profiling,dev [-- <content directory>]
  [--sparks=N] [--size=WxH] [--measure]`: the test scene's hall at night ([Light culling](#light-culling)), filled
  with colored sparks of 1 m range flying and bouncing between its walls (1,024 at first). Keys 1 to 5 set 256,
  1,024, 4,096, 16,384 or 65,536 sparks; U turns the culling off and on; V switches VSync; M runs the measurement
  series (each step 60 frames of warm-up then 300 measured, logged as a Markdown table, as in
  [performance.md](../performance.md#tiled-light-culling-78-december-2026); the bloom at `Half`, then once at
  `Quarter` and once off, [performance.md](../performance.md#bloom-80-december-2026); SMAA, then once FXAA, once TAA and
once off, [performance.md](../performance.md#anti-aliasing-91-december-2026),
[performance.md](../performance.md#temporal-anti-aliasing-94-december-2026)); `--measure` runs it at
  start. Same
  content as `test_scene`. The floor must show pools of colored light moving with the sparks; turning the culling
  off must change nothing on screen but the frame time; F3's overlay counts the lights and the overflowing tiles;
  F4 shows the heat map, red along the silhouettes, with magenta tiles and a warning from about 4,096 sparks.
- `cargo run -p fresnel_platform --example showcase --release --features dev,profiling [-- <content directory>]
  [--size=WxH] [--measure] [--decals] [--fog] [--lights] [--graded]`: the first stylish render and the [quality presets](#quality-presets). The test model
  walks through a long, dark nave built from the test scene's props (two rows of pillars, four braziers whose fires
  and flames flicker together, barrels, polished metal balls on their pedestals, a faint moon), the camera following
  it, and fires glowing orbs (the test scene's `orb`, white at its heart and blue at its rim) that light what they
  pass and vanish against pillars and walls: W A S D (Z Q S D), the arrows or the left stick walk; Space, the
  gamepad's South button or its right trigger fire ahead, the left mouse button towards the cursor. 1 to 4 choose
  Low, Medium, High, Ultra; X, B and L change the anti-aliasing, the bloom (half, quarter, off) and the light limits,
  making a custom profile; T switches the tonemapper, V VSync; each change is logged and F3's overlay shows the
  quality. M (or `--measure`) measures every preset over one lap of an autopilot walking and firing, VSync off, and
  logs a Markdown table ([performance.md](../performance.md#quality-presets-81-december-2026)); M again stops it.
  Content as `test_scene`, plus the orb (commands at the top of `examples/showcase/main.rs`). The orbs must glow
  and light the floor, the pillars and the metal in cold blue against the fires' orange; every preset and option
  must switch at once, without a pause or a black frame. `--decals` covers the floor with 256 scorch marks, the
  test scene's `scorch`, to measure the [decals](#decals)
  ([performance.md](../performance.md#decals-102-december-2026)); `--fog` lays mist on it; `--lights` hangs a lamp
  (a spot light) over each metal ball and sets four panels of light (area lights) on the walls, all casting shadows;
  `--graded` grades the middle of the nave: the four together measure M8's additions at once
  ([performance.md](../performance.md#m8-together-190-december-2026)).
- `cargo run -p fresnel_platform --example minigolf_hole --release --features dev [-- <content directory>]`: M8's
  demo, a mini golf hole in a crypt lit by every light of the engine (commands and layout at the top of
  `examples/minigolf_hole/main.rs`). The doorway's cold light must lie over the tee, the moon's cone light up over
  the cup when the ball enters the sanctuary, seen in the haze, the braziers light up as the ball passes, flicker
  and cast shadows, the sanctuary's mist glow around its fires and its grading turn colder and greener as the view
  enters it, the puddles catch the fires' glints, soot lie under the braziers.
- `cargo run -p fresnel_platform --example decals --release --features dev,profiling [-- <content directory>]`: the
  [decals](#decals). The test scene's hall at night, its back walls standing, lit by the braziers; the test model
  walks back and forth through a pillar. A click lays a scorch mark under the cursor (30 seconds, then a 2-second
  fade); near a back wall, at its foot, aimed at it 45° down. X clears them, Q goes to the next preset, A, M and C
  as in `test_scene`. A larger mark lies from the start and stays. The marks must follow the flags' joints and climb
  the walls, lit by the fires as the stone around them, their embers glowing; never land on the walking model; hold
  still as the camera drifts. At Low, they lose their relief only. F4's `Decals` view shows their boxes and tints
  the model magenta. Content as `test_scene`, plus the wall and the scorch (commands at the top of
  `examples/decals/main.rs`).
- `cargo run -p fresnel_platform --example camera`: a 20 m ground grid, the axes (X red, Y green, Z blue) and a
  one-meter cube under each preset angle in turn (8 s each), with a yellow cross on the point under the cursor,
  which is also logged. The cross must stay exactly under the cursor at every angle and window size.

What shows through is covered by unit tests (each sprite's color gathered in draw order, none when no sprite shows
through; the colors' encoding, black showing through too; the area the silhouettes draw into, around the sprites
showing through, within the screen; the outline's reach as the shader has it; the saved form) and by the mini golf
demos, whose ball shows through the tree and the rails (`examples/minigolf_hole`).

### Limits

- Sprites' mipmaps stop at a quarter of their size: zoomed out beyond 4 texels per pixel, their textures alias.
  Highlights of polished metal, thinner than a pixel, still shimmer as the camera moves with SMAA and FXAA; the
  temporal anti-aliasing steadies them ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)).
- The temporal anti-aliasing softens the image a little, and what changes without moving faster than its history
  follows (a light switched on, a flash) for twenty frames or so; every draw into the G-buffer must write its motion.
- Sprites are opaque with hard edges, smoothed by the anti-aliasing ([Anti-aliasing](#anti-aliasing)): translucent
  sprites wait for the forward pass.
- Packed sprites write their own depth, so the GPU shades their hidden pixels before discarding them: overdraw of
  packed sprites costs their whole fragment shader.
- Plain sprites are flat billboards: a plain sprite crossing another sprite is cut along a straight line, at its
  anchor's depth.
- The camera does not keep what stands still on the same pixels: smooth, and steadied by the sprites' mipmaps;
  the temporal anti-aliasing steadies the rest; pixel art would need the view snapped to whole pixels and the final
  image shifted by the remaining fraction ([ADR 0030](../decisions/0030-smooth-camera-motion.md),
  [ADR 0047](../decisions/0047-anti-aliasing.md)).
- Debug lines are not hidden by what stands in front of them, and have no thickness.
- Quality presets: the bloom turned off keeps its levels in memory (a few MB) for when it comes back. The presets'
  costs on GPUs of the minimum tier are estimates until measured on such hardware.
- Shadows: what the camera does not see casts nothing, out of the screen or behind two nearer surfaces (one hidden
  layer, [ADR 0054](../decisions/0054-shadows-of-hidden-casters.md)); at most four lights cast shadows at once
  ([Shadows](#shadows)).
- Volumetric fog: shafts only from the shadow meshes, a cell's detail, no mist shadowing itself
  ([Volumetric fog](#volumetric-fog)).
- Lighting: tiles over silhouettes list every
  light between the prop and what lies behind it: splitting their depth (2.5D culling) would help if games show
  it matters.
  Emission lights nothing around it. Area lights are rectangles only (no disc), their shadows cast from their center,
  their penumbra not widened by their size ([Light test](#light-test)); their reflection is 10 % off the exact integral at a
  roughness of 0.6, less below ([ADR 0079](../decisions/0079-spot-and-area-lights.md)).
- Bloom: a highlight of a pixel or two on polished metal glows about as much as a white pixel however bright it is,
  so that it never flickers ([ADR 0046](../decisions/0046-physically-based-bloom.md)); specular anti-aliasing,
  which would let it bloom, waits for mipmapped normals ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)). The glow spreads in screen space: what is out of view spreads nothing into it.
- Animated sprites: animations always loop, without events or blending; names are `&'static str`, known when the
  game is built; a camera turning around the scene would need the yaw the sprites were rendered at. Re-exporting a
  sprite may show a frame or two of its new description over its previous atlas, while the atlas decodes
  (development builds only).

## Quality presets

Implemented ([issue #81](https://github.com/PolyFacto/Fresnel/issues/81),
[ADR 0051](../decisions/0051-quality-presets.md)), per [ADR 0011](../decisions/0011-hardware-targets.md): every
costly effect has a cheaper path or an off switch, gathered in **one resource, `RenderQuality`**, the player's
settings, which the game's settings menu edits. It changes what the frame costs, never what the scene looks like:
the look is the game's (`Tonemapping`, `Bloom`'s reach, the volumes' `PostProcess`).

```rust
// The player chose Low, then turned the bloom off: a custom profile.
let quality = RenderQuality { bloom: None, ..QualityPreset::Low.quality() };
assert_eq!(quality.preset(), None);
world.insert_resource(quality);
```

| | Low | Medium | High (default) | Ultra |
|---|---|---|---|---|
| `anti_aliasing` | `Fxaa` | `Smaa` | `Taa` | `Taa` |
| `bloom` | `Some(Quarter)` | `Some(Half)` | `Some(Half)` | `Some(Half)` |
| `light_culling`: lights / per tile | 1,024 / 64 | 2,048 / 128 | 4,096 / 256 | 8,192 / 512 |
| `shadows`: resolution, steps, lights | half, 8, 2 | half, 12, 3 | half, 16, 4 | full, 24, 4 |
| `decal_relief` | `false` | `true` | `true` | `true` |
| `volumetric_fog`: columns × rows × slices | `None` | 80 × 45 × 32 | 160 × 90 × 64 | 160 × 90 × 64 |
| `reflections`: resolution, steps | `None` | half, 32 | half, 32 | full, 32 |
| GPU memory of these options at 1080p, 4K | 36 MB, 146 MB | 75 MB, 296 MB | 96 MB, 383 MB | 197 MB, 791 MB |
| GPU frame of the showcase, reference GPU, 1080p and 4K | 0.68 ms, 2.29 ms | 0.82 ms, 2.58 ms | 0.88 ms, 2.92 ms | 1.49 ms, 5.44 ms |

- **Presets are values**: `QualityPreset::quality()` gives every option; any can then be changed.
  `RenderQuality::preset()` recognizes a preset, `None` for a custom profile. `Display` writes it as the profiling
  overlay shows it: `High (TAA, bloom 1/2, lights 4096/256)`, `Custom (FXAA, bloom off, lights 1024/64)`; the
  overlay shows the shadows, the volumetric fog and the reflections on lines of their own:
  `Shadows: 1/2, 16 steps, 4 lights`, `Volumetric fog: 160×90×64`, `Reflections: 1/2, 128 steps`.
- **Switching** takes effect at the next frame: the renderer makes again what an option needs (the anti-aliasing's
  images, the bloom's levels, the tiles' lists, the shadows' and the reflections' images), with no pause; switching the anti-aliasing to TAA starts its
  history empty, a frame's light alone.
- **Saving**: `RenderQuality` and its options read and write as RON (serde), options a saved profile lacks taking
  their default. A game keeps the preset's name when `preset()` gives one, a custom profile whole.
- **Memory**: what the options make besides what every preset pays (the G-buffer, 52 MB at 1080p, and the light
  buffer, 8 MB): the anti-aliasing's images, the bloom's levels, the tiles' lists, the shadows' images and the
  reflections' (23 MB at 1080p at half resolution, 41 MB at full). The
  decals' relief adds its copy of the normals, 17 MB at 1080p and 66 MB at 4K, the first frame a decal is drawn:
  not in the row above, which a scene without decals pays. The volumetric fog's cells and lists, 4.6 MB at Medium,
  37 MB at High and 52 MB at Ultra at any resolution, are made the first frame a fog volume is in view, then kept:
  not in the row above either.
- **Costs**: [performance.md](../performance.md#quality-presets-81-december-2026), shadows included
  [there](../performance.md#shadow-pass-83-december-2026). On the reference GPU, Low to High take 0.7 to 0.9 ms at
  1080p (a run whose clocks were low: a quarter less in others), Ultra 1.5 ms (its shadows at full resolution);
  Low saves a fifth at 1080p and at 4K against High. GPUs of GTX 1050 Ti class (about a twentieth of the reference)
  would take around 11 ms at 1080p at Low: well within 60 FPS, to confirm on the hardware
  ([issue #105](https://github.com/PolyFacto/Fresnel/issues/105)).
- **No HDR precision option**: the light buffer stays 11- and 10-bit floats; half floats changed nothing visible
  ([ADR 0051](../decisions/0051-quality-presets.md)).
- **Effects to come** each bring their option, from their own milestone: global illumination, particles' density.

## Rendering milestones (indicative order)

1. Window, wgpu, plain sprites
2. G-buffer + direct PBR lighting + light culling
3. Bloom + tonemapping + basic post-processing
4. Shadows
5. Spot and area lights, volumes and post-processing, deferred decals (M8 Light test)
6. Reflections (M9 Reflections v1)
7. Effects: GPU particles (M10 VFX v1)
8. Radiance cascades
