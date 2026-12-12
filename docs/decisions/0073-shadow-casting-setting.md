# 0073 — What casts a model's shadows: a pack setting, its object, its collision or its sprite

- **Status**: Accepted
- **Date**: 2026-12-12

## Context
[ADR 0061](0061-shadow-meshes.md) made static models cast through a mesh, chosen **per object** by the collections
the founder already uses: what a model renders and collides casts through its mesh, its `Decor` in screen space,
its `Collision` nothing. It left one case open, a decor object casting an exact shadow, out of view included (a tree
whose shadow should cross the whole hole), and proposed for it a `Shadow` collection, a mesh modeled for the shadow
alone ([issue #134](https://github.com/PolyFacto/Fresnel/issues/134)). That collection raised two questions: whether
its stand-in replaces the screen-space shadow of what it stands for, and how an object would name its stand-in.

ADR 0061 also rejected **a choice per model** (cast by the collision, by a modeled mesh, or in screen space), the
founder's first proposal: a single choice would have broken the kit's pieces, whose decor (the cup's flag, the post's
lantern) must keep its screen-space shadow. Since then, models have their own settings, edited from the editor's
inspector ([ADR 0072](0072-per-asset-pack-settings.md)). The founder asked for the choice again, as one of them:
the object, the collision, or screen space. **This reopens ADR 0061's rejection**, for two new reasons: the
founder's explicit wish for a setting over a collection, and that the setting now has a home and a panel.

## Decision
- **`shadow` in a model's pack settings, one of three ways**, the render reading it:

  | `shadow` | What casts the shadows of a static model |
  |---|---|
  | `object` (default) | What it renders and collides, through its mesh; its `Decor` in screen space (ADR 0061, unchanged) |
  | `collision` | Its collision mesh, `Collision` stand-ins included, for the whole model: nothing it renders casts in screen space |
  | `screen_space` | Its sprite, in screen space (ADR 0052): no mesh |

- **`object` keeps ADR 0061's rule per object** rather than taking every rendered object into the mesh: the post's
  torch shines from inside its lamp, in `Decor`; in the mesh, the lamp would close the light in. The rule stays the
  default: no model rendered before changes.
- **`collision` gives the issue's tree its shadow**: the trunk and foliage in `Decor`, a stand-in in `Collision`,
  modeled a little inside them, since the shadow it casts falls on the tree too. Every pixel the model renders gets
  ADR 0061's zero thickness: nothing casts twice. The stand-in collides: beside the course, no ball reaches it.
  A model whose collision is empty is refused, the setting saying to add a stand-in.
- **An animated model casts in screen space** whatever the setting: neither its mesh nor its collision follows its
  poses. `collision` on one is warned about; `object`, the default, is not.
- **A stale render is refused**: the render writes the setting it used into the rendered description
  (`shadow: collision`), and `pack` refuses a static sprite rendered otherwise than its settings now say, as it
  refuses other directions: `` `target/tree` was rendered casting its shadows by `object`, where
  `art/tree.pack.ron` asks for `collision`: render it again ``. A description without the field was rendered before
  it, by the object. The editor's notice says to render again when the setting changes.
- **The `Shadow` collection is dropped**: a stand-in is a collision object, and the choice a setting.

## Consequences
- The test kit gains a `tree`, a fir beside the course with `shadow: collision`, which the mini golf hole places
  inside its last bend: the lights around it throw its shadow across the lanes.
- A stand-in larger than what it stands for shades the model's own lit side: collision stand-ins made for the ball
  (a box around the post) suit `collision` only if they stay inside the rendered surfaces.
- Changing the setting means rendering the model again, seconds for a static prop.
- A decor object that should cast an exact shadow without any collision still has no way to: the founder chose the
  collision as its source; a game needing it would bring the case back.

## Rejected alternatives
- **The `Shadow` collection** (issue #134): a collection the founder must model and name, where a setting says the
  same for the cases the games have, through the collision objects already modeled.
- **`object` taking every rendered object, `Decor` included**: the kit's post would have to cast in screen space,
  losing its rails' exact shadows under the ball's light.
- **A fourth value for ADR 0061's rule beside an `object` taking everything**: the founder asked for three.
- **Keeping both shadows of a decor object and its stand-in** (the darker of the two): no link to settle, but a
  choice per model is what the founder asked for.
