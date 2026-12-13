# Volume system

> Crate `fresnel_volumes`. Decided in [ADR 0080](../decisions/0080-volumes-and-post-processing.md)
> ([issue #186](https://github.com/PolyFacto/Fresnel/issues/186)); not implemented yet: volumes
> ([#187](https://github.com/PolyFacto/Fresnel/issues/187)), post-processing by volume
> ([#188](https://github.com/PolyFacto/Fresnel/issues/188)), the editor
> ([#189](https://github.com/PolyFacto/Fresnel/issues/189)), height fog
> ([#197](https://github.com/PolyFacto/Fresnel/issues/197)), volumetric lighting
> ([#198](https://github.com/PolyFacto/Fresnel/issues/198)).

A **generic volume system**: one mechanism, reused by several features. A place's mood (colder and darker in a
crypt, warmer in a clearing, mist at the bottom of a pit) is a volume: a shape in the world, and what it brings.

## Volumes

A `Volume` is a component on an entity whose `Position` places it, as lights are: scene files, scripts and the
editor handle it as any component.

| `Volume` field | Meaning | Default |
|---|---|---|
| `shape` | A `VolumeShape`, below | |
| `margin_m` | The blend margin, **outside the shape**: the weight is 1 inside, falling to 0 over `margin_m` beyond it (smoothstep of the distance); 0 is a hard edge | 0 |
| `priority` | Volumes apply in priority order, lowest first; equal priorities by entity, smallest first | 0 |

| `VolumeShape` | Fields | Placed |
|---|---|---|
| `Box` | `size_m`, `heading_deg` | Centered on the position, as a trigger zone, turned about the vertical |
| `Cylinder` | `radius_m`, `height_m` | Vertical, centered |
| `Sphere` | `radius_m` | Centered |
| `Polygon` | `points_m`, `height_m` | Drawn point by point on the ground around the position (points relative to it), from its height up `height_m`; concave allowed, edges never crossing. The most natural shape in isometric (a room, a crypt, a clearing) |
| `Everywhere` | | The **global volume**: weight always 1, no position needed |

## What volumes carry

Other components on the volume's entity; `fresnel_volumes` knows shapes and weights, each user blends its own.
**A volume changes only what it names**: each of their fields is optional.

| Component | Blended | Fields | Issue |
|---|---|---|---|
| `PostProcess` | At the reference point | Exposure (EV100), bloom intensity, white balance (temperature, tint), color balance (lift, gamma, gain, as Blender's), saturation, vignette, film grain | #188 |
| `Fog` | At each fogged point, on the GPU | `density` at `height_m`, `falloff_m` (exponential, denser below), `color` | #197, #198 |
| Reverb, filtering (muffled sounds), see [audio.md](audio.md) | At the listener | | Later |
| Environment map (reflections) | | | M9 |

**Blending**: each field starts from the engine's default; each volume naming it, in priority order, moves it towards
its own value by its weight. Global volumes set the base: a game's look is a global volume in its scene, edited in
the editor. Exposure blends in EV, colors per channel.

**The reference point** (`VolumeReference`, per game): `CameraTarget` (default, the point the view centers on) or
`Entity(entity)` (e.g. the player). Each frame, the presentation computes every volume's weight there, into a
resource listing those of nonzero weight in priority order, without allocating.

## Trigger zones stay apart

Gameplay triggers (enter and exit events: a hole's cup, a checkpoint, a boss area) are **trigger zones**
(`fresnel_physics`): the simulation's, each tick, against each ball, deterministic. Volumes are the presentation's,
at the camera's focus. A script reacting to the ball uses a trigger zone; one reacting to the mood (the music turning
sombre) reads `volumes.weight(entity)` from a presentation script. A trigger zone needing another shape than a box
takes the volumes' ([ADR 0080](../decisions/0080-volumes-and-post-processing.md#trigger-zones-stay-apart)).

## Scene files

```ron
// The crypt: colder, darker, its own mist.
(
    Position: (12.0, 4.0, 0.0),
    Volume: (shape: Polygon(points_m: [(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)], height_m: 3.0),
             margin_m: 1.0, priority: 1),
    PostProcess: (exposure_ev100: -0.5, temperature_k: 4500.0, saturation: 0.8),
    Fog: (density: 0.4, height_m: 0.3, falloff_m: 0.8),
)
```

## Editor

Volumes are drawn and edited directly in the isometric view (see [editor.md](../editor.md), #189), as trigger zones
are: veiled faces, the footprint on the ground; each shape's handles; a polygon edited point by point on the ground;
the margin as a fainter outline with its own knob. The inspector ticks which fields a volume names. While editing,
the scene view's focus is the reference point: panning into a volume previews its mood. Development builds draw
volumes as debug lines, and the profiling overlay lists the weights at the reference point.
