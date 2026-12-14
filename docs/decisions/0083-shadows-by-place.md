# 0083 — Shadows by place: every light casting them where it lights, each place choosing its four

- **Status**: Accepted
- **Date**: 2026-12-14

## Context

[Issue #223](https://github.com/PolyFacto/Fresnel/issues/223), the last of M8. [ADR 0053](0053-shadow-pass.md) gave
the shadow pass four channels for the whole screen: each frame they went to the four lights casting shadows that
brought the most light where the camera looked, and a light losing its channel faded its shadows out over 0.25 s,
the next fading its own in. The crypt of [#190](https://github.com/PolyFacto/Fresnel/issues/190) shows what that
costs a game: five braziers far apart, a moonbeam and a lit grate cast shadows, and they compete for four channels
although they rarely light the same place. As the ball rolls on, a brazier loses its channel and its shadows fade
away while it still lights the floor, and a brazier the ball lights shows its shadows half a second after its light.

The founder's rule: **no shadow appears or vanishes on screen unless a light casting shadows is switched on or off.**

What constrains it:

- **A pixel marches at most four lights**: the shadow pass's cost per pixel must stay close to today's, the Low
  preset at its target ([ADR 0011](0011-hardware-targets.md)).
- **Other engines bound shadows by place**: Unreal allows four overlapping shadowed stationary lights at any point
  and colors the lights' channels for the whole level; Unity's shadowmask does the same. The level then holds as
  many shadowed lights as the designer places.
- **WebGPU's default limits**: four bind groups, which the march already fills; it cannot bind the lights' buffers.

## Decision

- **Every light casting shadows in view casts them**: the directional light and every point, spot and area light
  whose `casts_shadows` is set, in view, holds a **shadow slot**, up to 32 (`MAX_SHADOW_SLOTS`, the bits of a
  `u32`). A light keeps its slot while it stays in view; a light coming into view takes the first free one; one
  leaving frees its own. Beyond 32 in view, the last offered light without shadows, and a warning every 5 s. Each
  slot carries a copy of its light's record and shape in the shadow pass's settings, since the march cannot bind
  the lights' buffers.
- **Each place chooses its lights**: each pixel of the shadows weighs every slot by the luminance of the illuminance
  its light brings there, unshadowed, to a surface facing it: the directional light's illuminance; a point, spot or
  area light's intensity, faded by its range, times what its cone lets out (a spot) or the cosine from its side (an
  area light), over the square of the distance (at least the 30 cm clearance). It keeps the `max_lights` (at most
  four) bringing the most, packed with the pixel as 6 bits each, sorted by slot, in a `R32Uint` image beside the
  visibility: **the pixel's slots**. The choice depends on the place alone, **not on the way its surface faces**:
  the foot of a wall and the floor before it are one place; weighed by their normals, the wall's pixels held no
  light behind them, and the floor, blended at the screen's resolution with them, lost its shadows along the wall's
  foot (a dotted line of light, seen in the crypt).
- **A light keeps its place until another brings twice as much there** (`TAKEOVER_RATIO`): the march reads the
  previous frame's slots at the pixel's reprojected position (where the depth agrees), and weighs the lights held
  there twice. A flickering fire or the passing ball does not swap a place's lights each frame.
- **History and blur follow lights, not channels**: the temporal pass reads each light's history from whichever
  channel the previous frame held it in at that place (`matched` in `shaders/shadow_settings.wgsl`), and starts it
  again only for a light new to that place or to its slot; the blur averages a light's shadows with the
  neighbors' for the same light; the screen's mask takes the slots of the nearest pixel of the shadows in depth and
  blends the neighbors' values for the same lights. The lighting reads a light's shadows by its slot; a light that
  a place does not hold lights it without shadows.
- **The fades are gone**: a light's shadows never leave a place while it lights it among the four strongest, so
  nothing has to fade. `strengths`, `SHADOW_FADE_SECS` and the camera's target in the choice go with them.
- **Shadow maps per slot**: every slot of a point, spot or area light draws its own maps, as ADR 0061 and ADR 0079
  describe, into a run of layers of one array texture (six for a cube, one for a spot's frustum). The texture grows
  by doubling, up to 192 layers (a cube for each of 32 slots), and is packed again, every map drawn again, when a run
  no longer fits; still lights keep their maps and cost nothing after their first frame, as before.
- **Too many lights at one place is a fault of the level, shown and warned of**: the march marks a pixel
  `CROWDED` when a light it left out brings a tenth or more of the light casting shadows there (`CROWDED_SHARE`: a
  fainter one would not show its missing shadow). Every eighth pixel each way counts into a buffer the renderer
  reads back a few frames later (`Renderer::crowded_shadows`): the share of the frame so crowded. The `Shadows`
  debug view stripes those places in red, the log warns every 5 s, and the editor's status bar says so while the
  scene view shows some.
- **`ShadowQuality::max_lights` now counts per place**: the presets keep their values (Low 2, Medium 3, High and
  Ultra 4), what a pixel pays for.
- **The `Shadows` debug view** tints each light's shadows in its slot's color (eight colors, repeating), and
  circles each light at a point in the same color.

## Consequences

- In the crypt, every brazier, the moonbeam and the grate cast their shadows wherever they light; walking the
  camera or the ball through it changes no shadow. Shadows change only where a place's lights change: a light
  switched on or off, or, in a place crowded beyond `max_lights`, one coming to bring twice another's light.
- **It costs more**: on the reference GPU, at 1080p in the showcase's nave with every M8 light (eleven casting
  shadows), the frame grows by 0.18 ms at Low, 0.29 ms at High, 0.75 ms at Ultra (full resolution); in the crypt by
  about 0.1 ms at High ([performance.md](../performance.md#shadows-by-place-223-december-2026)). Each place now
  marches the lights lighting it instead of the camera's four, chooses them (about 0.03 ms at Low), and the
  temporal step, the blur and the lighting match lights by slot. The choice and the matching compare whole vectors
  of slots (`slots_of`, `matched_slot`): written with arrays indexed in loops, they cost three times as much, the GPU
  keeping the arrays in memory. On the minimum tier, by estimate, about 3.5 ms more at Low in that showpiece, which
  already missed 60 FPS, and 2 ms in the crypt: which lights cast shadows is the level's lever.
- GPU memory: 8 more bytes per pixel of the shadows (the slots, this frame's and the previous one's), 72 in all:
  37 MB at 1080p at half resolution. The point lights' maps grow with the lights casting shadows in view instead of
  four: 6 MB a point light at High (512 a side), 1.5 MB at Low and Medium; the crypt's nine lights need 49 layers,
  about 50 MB at High where ADR 0053's 24 took 25 MB.
- In the crypt, three braziers, the grate and the doorway's panel meet on a few spots of the course, a few tenths of
  a percent of the screen: the debug view stripes them and the log warns. Nothing shows there, the light left out
  having nothing to shadow, but the level is the one to change (a light without shadows, a shorter range).
- A place where more than `max_lights` lights cast shadows still loses the faintest's shadows; the choice there is
  stable, and the editor points at it.
- Supersedes [ADR 0053](0053-shadow-pass.md)'s "four channels, one pool of slots" chosen where the camera looks and
  its fades, and the "at most four lights cast shadows at once" of its consequences.

## Rejected alternatives

- **Choosing per tile of the screen** (the light culling's tiles), as the issue first proposed: tiles move with the
  camera, so a light's place in the four would change as the camera pans; the choice per point of the world stays.
- **Channels colored for the whole level** (Unreal's stationary lights): four colors such that no two overlapping
  lights share one. The crypt's braziers' 4 m ranges overlap pairwise along the course; the coloring would refuse
  the level, where per place it holds.
- **Weighing a light by the surface's normal** (its illuminance on the surface as it faces): the first build did; it
  left a dotted line of light at the foot of every wall (see above), and normal maps made the choice noisy.
- **A fifth channel or more**: a wider visibility image and a march over more lights at every pixel, for places
  that a level can avoid.
