# Volume system

> Crate `fresnel_volumes`. Decided in [ADR 0080](../decisions/0080-volumes-and-post-processing.md)
> ([issue #186](https://github.com/PolyFacto/Fresnel/issues/186)). Implemented: volumes and their weights
> ([#187](https://github.com/PolyFacto/Fresnel/issues/187)), what they carry: post-processing by volume
> ([#188](https://github.com/PolyFacto/Fresnel/issues/188)), height fog
> ([#197](https://github.com/PolyFacto/Fresnel/issues/197)), volumetric lighting
> ([#198](https://github.com/PolyFacto/Fresnel/issues/198)); and the editor's handles
> ([#189](https://github.com/PolyFacto/Fresnel/issues/189)).

A **generic volume system**: one mechanism, reused by several features. A place's mood (colder and darker in a
crypt, warmer in a clearing, mist at the bottom of a pit) is a volume: a shape in the world, and what it brings.

## Volumes

A `Volume` is a component on an entity whose `Position` places it, as lights are: scene files, scripts and the
editor handle it as any component.

| `Volume` field | Meaning | Default |
|---|---|---|
| `shape` | A `VolumeShape`, below | |
| `margin_m` | The blend margin, **outside the shape**: the weight is 1 inside, falling to 0 over `margin_m` beyond it (smoothstep of the distance: no kink where the fade starts or ends); 0 is a hard edge | 0 |
| `priority` | Volumes apply in priority order, lowest first; equal priorities by entity, smallest first | 0 |

| `VolumeShape` | Fields | Placed |
|---|---|---|
| `Box` | `size_m`, `heading` (radians in code and scripts, `heading_deg` in scene files) | Centered on the position, as a trigger zone, turned about the vertical: its own y axis points along its heading, a compass seen from above (0 along +Y, 90° along +X) |
| `Cylinder` | `radius_m`, `height_m` | Vertical, centered |
| `Sphere` | `radius_m` | Centered |
| `Everywhere` | | The **global volume**: weight always 1, no position needed |

A volume's **weight** at a point (`Volume::weight`) comes from its shape's distance to the point
(`VolumeShape::distance`: 0 inside or on the surface; for a box, the distance to its nearest face, edge or corner,
measured in its own turned axes; for a cylinder, across and along its axis combined): 1 inside, then
`1 − smoothstep(distance / margin_m)` across the margin, 0 beyond. A shaped volume without a `Position` weighs 0.

**Later**: a polygon drawn point by point on the ground with a height, fitting a room of any outline; a turned box
stands for it until then ([roadmap](../roadmap.md), Later).

## The weights, each frame

**The reference point** (`VolumeReference`, a resource per game): `CameraTarget` (default, the point the view
centers on) or `Entity(entity)` (e.g. the player: where it is drawn this frame, its interpolated `Position`; the
camera's target again while it is gone or has no `Position`).

**`VolumeWeights`**, a resource: the volumes weighing something at the reference point (`VolumeWeight`: entity,
priority, weight), in the order they apply, contiguous; `point()` is where they were weighed, `weight(entity)` one
volume's weight (0 for any other entity). The presentation stage `volumes.weigh` computes it each frame: every
volume, against one point, without a spatial index (a level holds a few dozen). It is an exclusive system: it reads
the reference entity's position and every volume's, weighs them into storage it keeps, then swaps that storage with
the resource's, so that **nothing is allocated once both have grown** (checked by a test counting the allocator's
calls). Volumes stand at their interpolated `Position`, as everything drawn.

**Where it runs**: `fresnel_volumes::add_volumes(app, camera_target)` adds the resources, the stage, and the scene
files' and scripts' knowledge of `Volume`. Only `fresnel_render` knows the camera, and `fresnel_volumes` never
depends on it: `add_render_systems` calls `add_volumes` with a function reading the `Camera`'s target, right before
its own stage, `render.prepare`. Games add nothing. The weights therefore follow the camera of the frame drawn,
after the game's systems and its presentation scripts moved it: what the renderer blends (#188) matches the
picture; **a presentation script reading a weight sees the last frame's**, 16 ms late at 60 Hz.

## What volumes carry

Other components on the volume's entity; `fresnel_volumes` knows shapes and weights, each user blends its own.
**A volume changes only what it names**: each of their fields is optional.

| Component | Blended | Fields | Issue |
|---|---|---|---|
| `PostProcess` | At the reference point | Exposure (EV100), bloom intensity, the screen-space reflections' intensity and max roughness, white balance (temperature, tint), color balance (lift, gamma, gain, as Blender's), saturation, vignette, film grain | Implemented, #188 ([rendering.md](rendering.md#post-processing)) |
| `Fog` | At each fogged point, on the GPU | `density` at `height_m`, `falloff_m` (exponential, denser below), `color` | Height fog implemented, #197 ([rendering.md](rendering.md#height-fog)); volumetric lighting #198 |
| Reverb, filtering (muffled sounds), see [audio.md](audio.md) | At the listener | | Later |
| `AmbientLight` | At each lit point, on the GPU | `sky`, `ground`, `illuminance_lux`: what the place is lit by from all around, what its polished surfaces reflect where the screen has nothing, and what lights its mist ([ADR 0084](../decisions/0084-reflections.md)). Without a `Volume`, the scene's: the light of everywhere a volume says nothing | Implemented, #194 ([rendering.md](rendering.md#the-ambient-light-by-place)) |
| Environment map (reflections) | | | Later, when a game needs one ([ADR 0084](../decisions/0084-reflections.md)) |

**Blending**: each field starts from the engine's default; each volume naming it, in priority order, moves it towards
its own value by its weight: `value = mix(value, volume's, weight)`. Global volumes set the base: a game's look is a
global volume in its scene, edited in the editor. Exposure blends in EV, colors per channel.

In code, a user implements `VolumeEffect` for its component: `type Blended` (every field resolved, its `Default`
the engine's defaults) and `blend_into(&self, blended, weight)`, which calls `mix_field(&mut blended.field,
self.field, weight)` for each optional field (a value implementing `Mix`: `f32`, and `fresnel_render`'s `Color`, per channel). Then
`weights.blend::<PostProcess>(world)` gives the blended values at the reference point: each volume weighing
something and carrying the component, in the order they apply. Tested: priorities, equal priorities, nested volumes,
a field named by one volume only, two global volumes.

What is blended on the GPU (`Fog`, `AmbientLight`) is gathered the same way, by `fresnel_render`'s
`PlacedVolumes<T>`: each volume carrying the component, at its position between ticks, in the order they apply; the
renderer copies those the camera may show into a buffer, shapes and margins with them, and the shaders share the
shapes' distances and the fade (`shaders/volume_shape.wgsl`).

## Trigger zones stay apart

Gameplay triggers (enter and exit events: a hole's cup, a checkpoint, a boss area) are **trigger zones**
(`fresnel_physics`): the simulation's, each tick, against each ball, deterministic. Volumes are the presentation's,
at the camera's focus. A script reacting to the ball uses a trigger zone; one reacting to the mood (the music turning
sombre) reads `volumes.weight(entity)` from a presentation script. A trigger zone needing another shape than a box
takes the volumes' ([ADR 0080](../decisions/0080-volumes-and-post-processing.md#trigger-zones-stay-apart)).

## Scene files

```ron
// The crypt: colder, darker, its own mist, lit by a twentieth of the light outside.
(
    Position: (15.0, 6.0, 1.5),
    Volume: (shape: Box(size_m: (6.0, 4.0, 3.0), heading_deg: 30.0), margin_m: 1.0, priority: 1),
    PostProcess: (exposure_ev100: -0.5, temperature_k: 4500.0, saturation: 0.8),
    Fog: (density: 0.4, height_m: 0.3, falloff_m: 0.8),
    AmbientLight: (illuminance_lux: 1.0),
)
// The scene's look: a global volume, without a position.
(
    Volume: (shape: Everywhere),
)
```

`Volume` is an engine component of scene files ([scenes.md](scenes.md)): `shape` is `Box(size_m, heading_deg)`,
`Cylinder(radius_m, height_m)`, `Sphere(radius_m)` or `Everywhere`; a heading, a margin and a priority of 0 are left
out. `PostProcess`, `Fog` and `AmbientLight` are `fresnel_render`'s ([Post-processing](rendering.md#post-processing),
[Height fog](rendering.md#height-fog), [The ambient light by place](rendering.md#the-ambient-light-by-place)),
every field left out when not named.

## From Luau

`Volume` is read and written as any component ([scripting.md](scripting.md#components)):

```lua
Volume[crypt].margin_m = 2
Volume[crypt].heading = math.rad(45)           -- a box's sizes: size_m, heading
local flash = world.spawn({ Volume = { priority = 100 } })   -- global until given a shape
world.spawn({ Position = p, Volume = { shape = "Sphere", radius_m = 3, margin_m = 1 } })
if Volume[pit].radius_m == nil then ... end    -- nil where the shape lacks it
```

A shape's sizes are fields of their own, nil for a shape without them; writing one there stops the script with an
error (`a Box volume has no radius_m`). A new `shape` starts at its default size (a 1 m cube, a cylinder of 1 m
radius and 2 m high, a sphere of 1 m radius); fields given together are set shape first.

Presentation scripts read the weights through the `volumes` library: `volumes.weight(volume)`, from 0 to 1, as of
the last frame drawn. The simulation's scripts do not have it: the simulation must not depend on the camera.

## Debugging

- **The volumes' debug view** (`dev` builds, F4 until `debug view: Volumes`, or the editor's View menu): the picture,
  each volume's shape drawn in cyan lines and its margin fainter around it ([rendering.md](rendering.md#debug-view)).
- **The profiling overlay** (F3): the reference point, then each volume weighing something there, in the order they
  apply: its first tag (or its entity), its shape, its weight
  ([rendering.md](rendering.md#profiling-overlay)).
- **The demo**: `cargo run -p fresnel_platform --example volumes --features dev,profiling --release`: a turned box,
  a cylinder and a sphere, each with a margin, around a global volume; the camera's target goes round through each,
  their weights listed on screen (Space pauses).

## Editor

Volumes are made from Edit › New volume › and drawn and edited directly in the isometric view
([editor.md](../editor.md#volumes-and-decals), #189), as trigger zones are: veiled faces, the footprint on the
ground; each shape's handles (a box's faces, turned by the selection's ring; a cylinder's radius and ends; a
sphere's radius); the margin as a fainter outline with its own knob. A global volume has no handle: its icon stands
in the view's top row. The inspector picks the shape in a list and ticks which fields a volume names (its look, its
fog, its ambient light), each starting at the engine's default. While editing, the view's center is the reference point: the editor lends its camera to the
edited world, and panning into a volume previews its mood. View › Volumes draws every volume.

## Performance

Weighing 100 volumes of every shape against the reference point costs **1.35 µs** a frame
([performance.md](../performance.md#volumes)): nothing to optimize for the few dozen a level holds.
