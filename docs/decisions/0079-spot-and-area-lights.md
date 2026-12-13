# 0079 — Spot and area lights: Blender's units and cone, rectangles lit through our own LTC tables, one list of lights

- **Status**: Accepted
- **Date**: 2026-12-13

## Context

[Issue #181](https://github.com/PolyFacto/Fresnel/issues/181), the second of M8. The engine has point, directional and
ambient lights ([ADR 0043](0043-deferred-lighting-and-light-units.md)); the founder wants a lamp's cone on the green,
a lit window, a neon strip, a glowing panel. This fixes how spot and area lights are described and computed before
#182 (spot lights), #183 (area lights), #184 (their shadows) and #185 (the editor) write them.

What constrains it:

- **Blender is the reference** ([ADR 0078](0078-light-test-against-blender.md)): a light set in Blender must carry its
  numbers over by the rule of 683 lm/W, and each light is checked against Cycles in the light test.
- **Highlights matter**: M9 is about polished metal and wet stone, where an area light shows as a long, sharp
  highlight. Approximations that blur it into a spot defeat the point of the light.
- **Entities have no rotation**: a `Position`, and `Turn`'s quarter turns for pieces. Lights that point somewhere must
  carry their own direction, as the `DirectionalLight` does with its heading and elevation.
- **Culling and shadows exist**: tiled culling lists lights per tile in their order, the brightest kept beyond the
  limits ([ADR 0044](0044-tiled-light-culling.md)); four shadow channels go to the lights bringing the most light
  where the camera looks ([ADR 0053](0053-shadow-pass.md)), static meshes casting through shadow maps
  ([ADR 0061](0061-shadow-meshes.md)).

Two prototypes settled the open questions (not kept, see Consequences for their numbers):

1. **Cycles 4.5 as an oracle**: spot and area lights over a white matte floor, direct light only, read back as
   floats and compared with candidate formulas.
2. **Linearly transformed cosines fitted to our own GGX**, compared with a representative point against the exact
   integral of a 1 × 0.5 m panel over a floor seen from a 30° camera.

## Decision

### Spot lights

- **A `SpotLight` component**, at its entity's `Position`, moving smoothly between ticks like a point light:
  `color`, `intensity_lm`, `range_m`, `cone_angle` (the cone's full angle, up to 180°), `cone_blend` (0 to 1, the
  softness of its edge), `aim_heading` and `aim_elevation` (the way it shines: heading as the camera's yaw, elevation
  from the horizon, −90° straight down), `casts_shadows`. `aim()` gives the unit vector.
- **The cone masks, it does not concentrate**: a spot of 800 lm lights along its axis exactly as a point light of
  800 lm; narrowing the cone darkens nothing inside it. This is Cycles' rule, measured: a spot of *P* W is a point of
  *P* W times its mask, within 0.3 %. Its `intensity_lm` is therefore the bulb's, as if bare, not the light the cone
  lets out.
- **The edge is Blender's**: `smoothstep((cos θ − cos(cone_angle / 2)) / ((1 − cos(cone_angle / 2)) · cone_blend))`,
  θ the angle from the axis; a hard edge at a blend of 0. Measured against Cycles at 60°, 90° and 120° and blends of
  0, 0.5 and 1: within 0.3 %, with no cosine factor besides. `cone_angle` is Blender's *Spot Size*, `cone_blend` its
  *Blend*; their defaults are Blender's, 45° and 0.15.
- Its range fades it as a point light's (`(1 − (d/r)⁴)²`).

### Area lights

- **An `AreaLight` component**, at its entity's `Position` (the center of its shape): `color`, `intensity_lm`,
  `range_m`, `width_m`, `height_m`, `aim_heading`, `aim_elevation` (the way its lit side faces), `casts_shadows`.
- **A rectangle, lit on one side**, as Blender's. The width stays horizontal: it runs along the right of the aim's
  heading, so that a window in a wall stands upright and a panel facing straight down turns with its heading. No roll:
  a neon strip slanted across a wall waits for a game that needs it. **No disc or ellipse for now**: windows, strips
  and panels are rectangles, and a disc needs another integration (later, if a hole wants a round lamp).
- **Lumens of the whole light**: the luminous flux it sends out, as Blender's power with *Normalize* on, its default:
  a rectangle of Φ lm has a luminance of Φ / (π · width · height) cd/m², measured in Cycles within 0.3 %.
  Enlarging the panel spreads the same light over more surface. `luminance_nits()` gives it, so that the sprite
  drawing the panel can glow as bright as the light it gives (`emission_nits`).
- **Its range** is measured from the rectangle's nearest point, and fades it as a point light's.
- **Linearly transformed cosines** (Heitz et al. 2016) for the specular reflection: the rectangle's corners, turned by
  a 3 × 3 matrix read from a table by roughness and angle of view, clipped to the horizon, integrated edge by edge in
  closed form; a second table holds the reflection's magnitude and its Fresnel part, so that Schlick's Fresnel stays
  ours. The **diffuse light is the exact form factor** of the same rectangle, with no table.
- **The tables are ours**, fitted to the engine's own BRDF (GGX, height-correlated Smith,
  [lighting.wgsl](../../crates/fresnel_render/src/shaders/lighting.wgsl)), written from the paper, never copied from
  published tables or code: 64 × 64 cells, rows by roughness, columns by √(1 − cos θ) of the view. Fitting takes about
  a minute (65 s on one core of the development machine), too long for every start or every build: a command,
  `fresnel_tools ltc-fit` (spread over the job system), writes them into `fresnel_render`, where they are committed
  and embedded in the binary (about 100 KB). A test checks the embedded tables against the exact integral of a
  rectangle at a few roughnesses: a change to the BRDF without fitting them again fails it.

### Culling

- **One list of lights for every kind.** The GPU's lights become one buffer of 64-byte records: position and range;
  intensity and shadow channel; then by kind, a spot's axis and its cone's cosine and blend, or an area light's two
  half-sides (its normal their cross product); and the kind. Each tile lists them in the one order, the brightest
  first (by `intensity_lm`, comparable across kinds: a spot's lumens are those of the point light it masks, an area
  light's those it sends out), and the lighting adds them in that order, branching by kind: the culled picture stays
  identical to the unculled one. `LightCulling::max_point_lights` becomes `max_lights`, counting every kind;
  `max_lights_per_tile` too.
- **Each kind is tested as a sphere** against the tile's box, the exact test of ADR 0044, kept as it is:
  - a point light: its range, as now;
  - a spot light: the smallest sphere holding its cone cut at its range: for a half-angle *a* above 45°, centered
    *r* cos *a* along its axis, of radius *r* sin *a*; otherwise centered *r* / (2 cos *a*) along it, of that radius.
    A narrow spot lists itself in far fewer tiles than a point light of the same range;
  - an area light: its range plus half its diagonal around its center; tiles wholly behind its lit side are left
    out.
- **Their cost per pixel** is measured in #182 and #183 against a point light's on the light stress demo. A spot adds
  a dot product and a smoothstep to a point light's work; an area light reads two small textures and integrates four
  to five edges, several times a point light. If the 64-byte records slow point lights down measurably, the shape's
  half moves to a buffer of its own, read only by spots and area lights.
- **Three records per light** ([issue #182](https://github.com/PolyFacto/Fresnel/issues/182), amending the 64-byte
  records above): measured, they slowed point lights down (the culling 0.030 → 0.052 ms and the lighting
  0.193 → 0.216 ms at 4,096 lights in view, [performance.md](../performance.md#spot-lights-182-december-2026)). Each
  light now lies at the same index of three buffers: its bounding sphere (16 bytes), computed on the CPU, which the
  culling alone reads; what the lighting reads of every light (32 bytes: position and range, intensity, the kind
  and the shadow channel sharing one word); its shape (32 bytes), which the lighting reads only for spots and area
  lights. Point lights cost what they cost before spots, and the culling no longer computes spheres. One 32-byte
  record per light pointing to its shape, the spots' shapes alone in their buffer, was measured too: the culling,
  branching by kind to find the sphere, took 10 to 25 % longer than with the spheres apart.
- **Area lights as built** ([issue #183](https://github.com/PolyFacto/Fresnel/issues/183), amending the points above):
  - the tables are half floats, as the GPU filters them (`Rgba16Float` and `Rg16Float`): 48 KB, not 100 KB, within
    the prototype's error (0.23, 3.1 and 10.5 % at roughnesses 0.1, 0.35 and 0.6); fitting takes 6 s on 16 threads;
  - an area light's sphere reaches the culling with a negative radius, its sign telling the culling to read the
    light's shape and test the tile's box against its lit side: point lights and spots read nothing more;
  - the lighting has two entry points, compiled apart, one for frames without area lights: with the area lights'
    code in the one shader, point lights lit 15 to 40 % slower, the GPU running fewer pixels at once for the
    registers the area lights need. A frame with one area light in view lights all its lights through the other
    ([performance.md](../performance.md#area-lights-183-december-2026)).

### Shadows

- **Both join the pool of four channels**, weighed as point lights are: what they bring to the camera's target (a
  spot's intensity there through its cone, an area light's intensity towards it from its center).
- **A spot light's map is one perspective frustum over its cone**, drawn into one of the layers its channel already
  holds (a cube face's size): no memory added to the presets, and a narrow cone gets finer shadows than a point
  light's face. Cones wider than 120°, too wide for one frustum, cast through a cube as a point light does. It is
  drawn again only when its casters or the light change. Its screen march is a point light's.
- **An area light casts from its center**, through a cube (the faces behind its lit side skipped) and the screen's
  march, as a point light. **Its size does not widen the penumbra** in this version: shadows are blurred evenly, as
  every light's now. Cycles' shadows of a large panel soften with distance; the light test of #184 measures by how
  much, and the difference is written down as by design until a game needs more.
- **Shadows as built** ([issue #184](https://github.com/PolyFacto/Fresnel/issues/184), amending the points above):
  - a spot wider than 120° casts through a cube with its faces wholly behind it left blank, as an area light's: the
    plane through the light across its axis bounds any cone up to 180°, so the same rule serves both;
  - a blank face is cleared, not drawn: a point behind the light reads it as lit, where the light sends nothing. A
    panel facing straight down, or a window facing along an axis of the world, leaves one face blank; facing between
    two axes, two; slanted both ways, as the light test's panel, none;
  - an area light's cube reaches its range plus half its diagonal, as far as its light: its range counts from the
    rectangle, not its center;
  - measured: one frustum drawn in 0.017 ms where the spot's cube took 0.032 ms, the light test's few casters turning
    each frame ([performance.md](../performance.md#spot-and-area-light-shadows-184-december-2026)); at the end of a
    barrel's shadow under the test's panel, Cycles' penumbra spans 43 cm and the engine's 8 cm
    ([rendering.md](../architecture/rendering.md#light-test)): kept, as decided.

### Data

- **Scene files**, as the other lights (units and degrees in the names; `color` left out when white,
  `casts_shadows` when false):
  `SpotLight: (intensity_lm: 800.0, range_m: 8.0, cone_angle_deg: 45.0, cone_blend: 0.15, aim_heading_deg: 0.0, aim_elevation_deg: -90.0)`,
  `AreaLight: (intensity_lm: 2000.0, range_m: 6.0, width_m: 1.0, height_m: 0.5, aim_heading_deg: 90.0, aim_elevation_deg: 0.0)`.
- **Luau**: `SpotLight` and `AreaLight` as `PointLight` (#161): the same fields, angles in radians as
  `AnimatedSprite.heading`; spawned white and dark, reaching 5 m, a spot's cone and blend Blender's, both aimed
  straight down. Scripts animate them; the scene keeps its values.
- **The editor** (#185): icons; overlays for a spot's cone and its pool on the ground, an area light's rectangle and
  its lit side; gizmos to aim a spot, size its cone and its range, turn an area light and size it.
- **The light test** (#180) gains a spot and an area light; `light_reference.py` converts them: a spot of *P* lm is a
  Cycles spot of *P* / 683 W, *Spot Size* `cone_angle`, *Blend* `cone_blend`, radius 0, soft falloff off; an area
  light of Φ lm a Cycles rectangle of Φ / 683 W, *Normalize* on, its sizes, *Spread* 180°, unseen by the camera.

## Consequences

- A spot or an area light set up in Blender moves to the engine unchanged but for 683 lm/W, and back, as point lights
  and suns do now.
- A spot's lumens no longer measure the light it lets out: a narrow spot of 800 lm gives far less light in total than
  a bare bulb of 800 lm. The documentation says so; artists tune what they see.
- Highlights of panels and windows on polished surfaces keep their shape and brightness. Prototype, panel of
  1 × 0.5 m over a floor seen from 30°, error of the reflected light against the exact integral:

  | Roughness | LTC, relative RMS error | LTC, peak | Representative point, relative RMS error | Representative point, peak |
  |---|---|---|---|---|
  | 0.1 | 0.2 % | 1.00 × | 51 % | 0.45 × |
  | 0.2 | 1.3 % | 1.00 × | 52 % | 0.37 × |
  | 0.35 | 3.2 % | 0.99 × | 50 % | 0.38 × |
  | 0.6 | 10.5 % | 1.08 × | 53 % | 0.33 × |

- The engine holds 48 KB of fitted tables (about 100 KB planned, half floats since #183), in the repository, to fit again (one command) whenever the
  lighting's BRDF changes; the test says when.
- Point lights' records grow from 32 to 64 bytes: 256 KB for 4,096 lights, read by the culling for each tile. Measured
  in #182: too slow; 80 bytes in three buffers instead (320 KB for 4,096), the culling reading 16 of them.
- `max_point_lights` is renamed in `RenderQuality`'s saved profiles; no game has shipped, so no player's file breaks.
- Area lights' shadows are evenly soft where Cycles' widen with distance from the caster; a window's light shows it
  most.
- Aims are not interpolated between ticks, unlike positions: a spot a script swings fast steps at the tick rate on
  high refresh rates. To add when a game turns its lights quickly.
- Spot and area lights cost more per pixel than point lights, an area light several times more: the games use them
  for the lights a scene is built around (a few per hole), not for sparks.

## Rejected alternatives

- **A cone that concentrates the light** (lumens shared over the cone, as Filament can): the number would mean the
  light let out, but it would not carry over from Blender, and narrowing a cone would brighten it, which surprises
  when tuning.
- **A rotation for the lights** (a quaternion, or a rotation component for every entity): unreadable in a scene file
  and an inspector, and nothing else in the engine turns freely; heading and elevation are those of the sun and the
  camera, and their gizmo exists.
- **`heading` and `elevation` for the aim**, as the sun's: the sun's say where it stands, a spot's would say where it
  shines, the opposite way: `aim_` keeps them apart.
- **Area lights in luminance (cd/m²)**: resizing a panel would change the light it gives, and Blender's default
  counts power.
- **A representative point** for area lights (Karis 2013): cheaper, but half the energy and a third of the peak of a
  polished highlight in the prototype; wrong exactly where M9 needs it.
- **Fitting the tables at each start or each build**: a minute, or seconds spread over cores, for a result that only
  changes with the BRDF.
- **Published LTC tables**: not ours to ship, and fitted to another BRDF than the engine's.
- **Separate lists per kind of light**: three times the tiles' memory, and the brightest no longer kept across kinds
  beyond the limits.
- **A cone on `PointLight`** (an optional cone and aim): every point light would carry fields it does not use, and the
  inspector would show them; components of their own keep each light's fields its own.
- **A penumbra widened by the area light's size now** (a blocker search, as percentage-closer soft shadows): more
  shadow work for every light holding a channel, before the light test shows the difference matters for the game.
- **Disc and ellipse shapes now**: no light the first game needs is round.
