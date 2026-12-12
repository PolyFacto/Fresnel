# 0061 — Shadow meshes: what is rendered and collides casts through shadow maps, the rest in screen space

- **Status**: Accepted; the choice made per model by a pack setting, whose default keeps this rule per object, and
  the `Shadow` collection dropped, by [ADR 0073](0073-shadow-casting-setting.md)
- **Date**: 2026-12-11

## Context
Shadows are found in screen space ([ADR 0052](0052-screen-space-shadows.md), [0053](0053-shadow-pass.md),
[0054](0054-shadows-of-hidden-casters.md)): only what the camera sees, plus one hidden layer, casts a shadow, at most
`sun_reach_m` long. ADR 0052 refused 3D proxy shapes "for now": every model would have needed one, made by hand.

Since [ADR 0056](0056-collisions-v1-rolling-sphere-and-blender-collision.md), every model that collides already
exports its 3D shape from Blender: what is rendered collides, the `Decor` collection is rendered without colliding,
the `Collision` collection collides unseen (an invisible wall, a box standing for a detailed object). That is the
new reason to look again ([issue #126](https://github.com/PolyFacto/Fresnel/issues/126)). The first game makes it
pressing ([ADR 0055](0055-first-game-mini-golf-in-the-dark.md)): its main light is the ball's, a point light a few
centimeters above the felt, and screen space serves it badly. The march stops 30 cm before a point light (what glows
around a light must not hide it), so a rail beside the ball casts nothing from it; and the long shadows a light that
low throws run off the screen or behind other pieces.

The founder proposed that each model choose how it casts: its collision, a mesh modeled for its shadow, or screen
space. The test kit already shows that a choice **per model** fails: the `cup` collides but its flag is in `Decor`;
the `post`'s detailed lantern post is in `Decor`, and only a box stands for it in `Collision`. Cast by its collision,
the cup loses its flag's shadow and the post casts a box; to fix either, the founder would model a shadow for it.

## Decision
- **The choice is per object, made by the collections the founder already uses, with nothing new to set:**

  | Object in Blender | Casts its shadows |
  |---|---|
  | Rendered and collided (neither `Decor` nor `Collision`), of a static model | through its **mesh**, into shadow maps |
  | `Decor`, any object of an animated model, plain sprites | in **screen space**, as before |
  | `Collision` | nothing: unseen, it throws no shadow |

  A static model is one without animation (its single `static` animation): an animated model would need its mesh
  posed frame by frame.
- **Each surface casts once.** The render script marks the objects whose shadows a mesh casts (a custom property,
  read into a render pass by every material) and writes, where the front of a pixel shows one, a back depth equal to
  its depth: no thickness, hence no shadow in screen space (thinner than the march's 3 cm bias). The mark costs no
  memory: it lives in the back depth layer that exists already. Old packed sprites, without it, cast as before.
- **The shadow mesh is the sprite's, not the collider's.** The script exports those objects' triangles; the tool
  welds them and drops degenerate ones into `shadow.fshm` (a binary format of its own: vertices, triangles), which
  `pack` carries next to the packed sprite, whose description says it has one (`shadow_mesh: true`). Any entity
  drawing the sprite casts its mesh, placed at its position and turned as the direction it is seen from shows the
  model (a `Turn` turns it by its quarter turns, as it turns the collision). The mesh and the mark come from one
  render: they always agree, even for a piece placed without a `StaticCollider`, and a game without collisions
  (no list of surfaces) still gets them.
- **Shadow maps over the casters' triangles.** The presentation bakes every caster into one list of world-space
  triangles, again only when a caster appears, moves, turns, goes or reloads. For each light holding a channel of
  the shadows (ADR 0053): the **directional light** draws one orthographic map over the box holding every caster;
  a **point light** draws six, the faces of a cube around it. Depth only, both sides of every triangle, with a
  slope-scaled bias. **A map is drawn again only when what it shows changed** (the casters, or its light): still
  torches over a still course cost nothing after their first frame; the moving ball draws its six faces each frame.
- **Read by the march, before it marches.** For each channel, the pixel's map is read first (one comparison of the
  four nearest texels, from the pixel moved 3 cm along its normal and 3 cm towards the light): where it is dark the
  march is skipped, elsewhere the result is the darker of the two. The maps' shadows then go through the same
  history and blur as the rest: the same softness, channels and fades.
- **Their size is the player's setting**: `ShadowQuality::sun_map_px` and `point_map_px`.

  | | Low | Medium | High | Ultra |
  |---|---|---|---|---|
  | `sun_map_px` | 1,024 | 2,048 | 2,048 | 4,096 |
  | `point_map_px` | 256 | 256 | 512 | 512 |

- **Rejected for now: the `Shadow` collection** (a mesh modeled for the shadow alone), the founder's second option:
  no piece of the kit needs it, decor casting well enough in screen space. It is the way to give a decor object a
  long shadow out of view, when a game needs one.

## Consequences
- Pieces of a course cast exact shadows, out of view and behind other pieces included, with no work for the
  founder: a rail casts the ball's light across the course. Decor and characters keep their screen-space shadows.
- The ball's light casts shadows: the demo gives them to it, and to the torches.
- GPU memory, 4 bytes per texel: 4 MB (Low) to 64 MB (Ultra) for the directional light's map, 6 to 25 MB for the
  point lights' faces (four cubes), allocated only while a mesh casts. A scene without one holds a texel of each.
- Cost: see [performance.md](../performance.md#shadow-meshes-126-december-2026).
- A shadow mesh's triangles are drawn six times a frame by a moving light: the tool warns above 2,000 triangles a
  model, where detail belongs in `Decor`.
- The directional light's map spans every caster: its texels grow with the level (8 mm across 16 m at 2,048). A
  large world would need cascades: to add with the game that needs one.
- Moving obstacles (a windmill, [ADR 0056](0056-collisions-v1-rolling-sphere-and-blender-collision.md)) are
  animated, hence in screen space, until their mesh follows their animation.
- Amends [ADR 0052](0052-screen-space-shadows.md): "no 3D proxy shapes for now" and "what the camera does not see
  casts nothing" no longer hold for what static models render and collide.

## Rejected alternatives
- **A choice per model** (collision, a modeled shadow mesh, or screen space): see the context; per object, the
  collections already tell.
- **The collision mesh itself as the shadow**: it holds the `Collision` collection's invisible walls and stand-ins,
  which would cast; and a game without a list of surfaces exports no collision.
- **Rays traced against the casters' triangles** in a compute shader: no hardware for it on the minimum GPU, a
  structure to build and walk on the GPU, more code for the same answer.
- **Both kinds of shadow from every surface, the darker kept**: screen space's own mistakes (hollow shapes filled,
  trails at the screen's edge) would stay on the pieces.
- **A mark per sprite** (cast by mesh or in screen space): the decor of a piece (the cup's flag, the post) would lose
  its shadow.
- **The mark in a layer of its own**: more memory and another texture per page, where a back equal to the front
  already says "no thickness".
