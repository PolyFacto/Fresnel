# Asset pipeline

## Project settings

Implemented ([issue #57](https://github.com/PolyFacto/Fresnel/issues/57)), following
[ADR 0036](decisions/0036-project-settings.md). Each game has one `project.ron`, at the root of its repository,
**next to its content directory, not in it**: it holds what the engine and the asset tools must agree on.

```ron
// The game's project settings.
ProjectSettings(
    camera_elevation_deg: 30.0, // 0 = side view, 90 = top-down; 30 = 2:1 dimetric
    camera_yaw_deg: 45.0,       // compass heading: 0 faces +Y, 90 faces +X
    sprite_directions: 8,
    pixels_per_meter: 64.0,
)
```

| Setting | Meaning | Accepted | Default |
|---|---|---|---|
| `camera_elevation_deg` | How far the camera looks down, degrees | 0 to 90 | 30 (2:1 dimetric) |
| `camera_yaw_deg` | Where the camera faces, degrees, like a compass heading seen from above | Any number | 45 (facing +X+Y) |
| `sprite_directions` | Directions each sprite is rendered from, evenly spread around it | At least 1 | 8 |
| `pixels_per_meter` | Pixels of a pre-rendered sprite per meter of the world | Above 0 | 64 (a 1.8 m character is about 115 px high) |

- **Engine**: `ProjectSettings::load(path)` (`fresnel_assets`) reads the file at startup, and
  `Camera::for_project(&settings)` (`fresnel_render`) is the game's camera at that angle
  ([rendering.md](architecture/rendering.md#camera)). Angles are converted to radians. The game inserts the
  settings as a resource: animated sprites are drawn at its `pixels_per_meter`
  ([rendering.md](architecture/rendering.md#animated-sprites)).
- **Editor**: File › Project settings… edits it with the same checks, and saves it as it is written by hand,
  keeping its heading comments ([editor.md](editor.md#project-settings),
  [ADR 0071](decisions/0071-project-settings-panel.md)). `ProjectFile` holds the settings as the file writes them.
- **Tools**: the same function reads it, in `render` and `pack`; the Blender render script receives the values from
  `fresnel_tools`, since Blender's Python cannot read RON ([issue #58](https://github.com/PolyFacto/Fresnel/issues/58)).
  Its directory is the game's **root**, which the paths the tools record start from ([Pack settings](#pack-settings)).
- **Mistakes are reported**, never guessed at:
  - a field the settings do not have (a misspelled one), a value of the wrong type, or text that is not RON stops
    the loading with the file, line and column: `` invalid project settings `project.ron`: line 3, column 5:
    Unexpected field named `camera_yaw_dg` in `ProjectSettings`, expected one of `camera_elevation_deg`,
    `camera_yaw_deg`, `sprite_directions`, or `pixels_per_meter` instead ``;
  - a value out of its range stops it too: `` `camera_elevation_deg` is 120.0, expected between 0 and 90 ``;
  - a setting left out takes its default, with a warning: `` `pixels_per_meter` missing, using 64.0 ``.
- **Why not in the content**: everything in the content can be overridden by a mod, and a mod changing the angle
  would make every sprite of the game wrong. The settings describe how the content was made.
- The file is read once, at startup: changing the angle means rendering every sprite again (below).

## Pack settings

Implemented ([issue #73](https://github.com/PolyFacto/Fresnel/issues/73)), following
[ADR 0072](decisions/0072-per-asset-pack-settings.md). A sprite whose model needs otherwise than the project's
defaults has its own settings, in a file **next to its Blender model**, named after it: `hero.pack.ron` for
`hero.blend`. A model without the file takes the defaults.

```ron
// The sign: its text compresses badly, and it is always seen from the front.
PackSettings(
    directions: 1,              // the project's `sprite_directions` when left out
    mipmaps: 1,                 // smaller levels: 0 to 2; 2 when left out
    uncompressed: [albedo],     // layers kept uncompressed; none when left out
    shadow: screen_space,       // object, collision or screen_space; object when left out
)
```

```ron
// A floor's tile, laid on a 2 m grid.
PackSettings(tile_m: (2.0, 2.0))
```

| Setting | Meaning | Accepted | Default |
|---|---|---|---|
| `directions` | Directions the sprite is rendered from, evenly spread around it | At least 1 | The project's `sprite_directions` |
| `mipmaps` | Smaller levels of each page, each half the previous one ([Mipmaps](#mipmaps)) | 0 to 2 | 2 (the half and the quarter) |
| `uncompressed` | Layers stored uncompressed, which compression changes too much ([GPU compression](#gpu-compression)) | `albedo`, `orm`, `emission` | None |
| `shadow` | What casts the shadows of a static model ([Shadow mesh](#shadow-mesh)) | `object`, `collision`, `screen_space` | `object` |
| `decals` | Whether [decals](architecture/rendering.md#decals) land on the sprite | `true`, `false` | `true` for a static model, `false` for one rendered with animations (characters) |
| `decal` | Whether the model is a decal's image ([Decals](#decals)) | `true`, `false` | `false` |
| `flattens` | Whether the decal flattens what it lies on: its relief replaces the surface's, as still water levels the stone under it, so that it [reflects](architecture/rendering.md#reflections) as a flat surface ([Decals](#decals)) | `true` for a decal's image only, `false` | `false` |
| `tile_m` | The tile the model covers of a grid of its like, its sides along X and Y in meters ([Tiles](#tiles)) | Two sides above 0 | None: the model is not laid edge to edge |

- **When to use them**: fewer directions for a prop that never turns, or only by quarter turns (4); fewer mipmap
  levels for a sprite always seen up close (none at all saves a third of its memory, and narrows its gutters); a
  layer uncompressed when the pack's log shows it losing too much (fine text, sharp detail), at four times its
  memory; `shadow: collision` for decor whose shadow a simple stand-in should cast, exactly and out of view;
  `decals: false` for a prop that must stay clean (a sign to read), `decals: true` for an animated one that should
  keep its marks (a door); `tile_m` for every model laid edge to edge with others of its like (a floor's tile, a
  wall's stretch, a lane's piece).
- **Mistakes are reported**, as the project settings' are: an unknown field or layer stops the tools with the file,
  line and column; a value out of range names its setting: `` `mipmaps` is 3, expected between 0 and 2 ``. A layer
  listed twice is kept once.
- **`render`** renders the sprite's directions and casts its shadows as `shadow` says. **`pack`** packs its mipmaps
  and formats, stores what it shows beyond its tile behind its neighbors, and refuses a sprite rendered from other directions than its settings, or the project's, ask for:
  `` `target/sign` was rendered from 8 directions, where `art/sign.pack.ron` asks for 1: render it again ``; and a
  static sprite rendered casting its shadows otherwise than `shadow` says, likewise.
- **How the tools find them**: `render` passes the model's path from the game's root (the directory of
  `project.ron`) to the render script, which writes it into the rendered description (`model`); `pack` reads the
  settings from it, and carries the path into the packed description, where the editor finds it. Paths from the root
  are written with `/`, climbing out of it with `..` if the model lies elsewhere (the test kit's, in `target/`). A
  model no path leads to from the root (another drive) is rendered with a warning, and packed with the defaults.
- **Editor**: the inspector's `AnimatedSprite` section has a **Pack settings…** button, opening the settings of the
  sprite the selected entities draw ([editor.md](editor.md#pack-settings)).
- `PackSettings` (`fresnel_assets`) reads, checks and saves the file; it shares its machinery with the project
  settings (`SettingsFile`, `FileSetting`).

## From Blender to the game

1. **Modeling** in Blender (by the founder), with PBR materials.
2. **Blender render script**, run by `fresnel_tools render` ([below](#rendering-sprites-from-blender)):
   - orthographic camera **at the project's camera angle**, read from the project settings;
   - rendering from **N directions** (the project's, 8 by default, or the sprite's own: [Pack settings](#pack-settings));
   - for every animation frame: **albedo, normals, depth, back depth, roughness/metallic/AO, emission**, rendered **twice as
     large** as packed, each rendered pixel one surface ([below](#how-it-renders));
   - export of the anchor point (foot position on the ground) and animation metadata, in a description file
     ([the rendered sprite](#rendered-sprites-the-contract));
   - export of the model's **collision geometry** ([below](#collision)): what is visible collides, except the
     `Decor` collection; the `Collision` collection collides without being rendered; a face's surface is its
     material's name up to the first dot
     ([ADR 0056](decisions/0056-collisions-v1-rolling-sphere-and-blender-collision.md));
   - for a static model, export of its **shadow mesh** ([below](#shadow-mesh)): what is rendered and collides casts
     its shadows through it ([ADR 0061](decisions/0061-shadow-meshes.md)).
3. **Fresnel packing tool**, run by `fresnel_tools pack` ([below](#packing-sprites-into-atlases)):
   - frames **reduced to their packed size**, each layer filtered as what it means, silhouettes kept sharp;
   - assembly into **atlases**, frames trimmed to the model;
   - generation of a description file (animations, directions, anchors);
   - the collision geometry and the shadow mesh carried next to the sprite, unchanged;
   - **mipmaps**, each layer filtered as what it means ([below](#mipmaps));
   - **GPU compression** suited to each layer ([below](#gpu-compression)): BC7 for colors, BC4 for depths,
     uncompressed octahedral normals, encoded by `intel_tex_2`
     ([ADR 0041](decisions/0041-gpu-texture-compression.md));
   - each sprite's **own settings**, if its model has any: mipmaps, layers kept uncompressed
     ([Pack settings](#pack-settings)).
4. **Hot reload** in the editor and the game, in development builds only (file watching through `notify`, ADR 0032).

## Rendering sprites from Blender

Implemented ([issue #58](https://github.com/PolyFacto/Fresnel/issues/58)), following
[ADR 0037](decisions/0037-blender-sprite-rendering.md). **Tested on Blender 4.5.17 LTS** (Windows); the script
refuses any version other than 4.5.

```text
fresnel_tools render <model.blend> --output <directory> [--project <project.ron>] [--surfaces <surfaces.ron>]
    [--blender <executable>]
fresnel_tools test-model <model.blend> [--blender <executable>]
fresnel_tools test-scene <directory> [--blender <executable>]
fresnel_tools test-kit <directory> [--blender <executable>]
fresnel_tools light-reference <captures directory> --models <directory> [--blender <executable>]
fresnel_tools steadiness <frames directory> [--pan-px <pixels>] [--region <x>,<y>,<width>,<height>]
    [--heatmap <file.png>]
fresnel_tools ltc-fit <directory>
```

- `render` reads the project settings (`project.ron` in the working directory unless `--project` names one) and the
  model's [pack settings](#pack-settings) (`<model>.pack.ron` next to it, if any), starts Blender in the background
  on the model, renders every layer of every frame of every animation from every direction into the output
  directory, then checks that none is missing and logs a summary. It exports the model's
  collision with it, checked against the game's surfaces ([Collision](#collision)). The model's file is never
  modified.
- `test-model` builds the **test model**: a small character made of primitives, with an armature, two animations
  (`idle`, 24 frames, and `walk`, 16 frames, at 24 fps), emissive eyes, a metallic belt and a nose showing where
  it faces. It exists so that the pipeline can be tried without a game's model; nothing from a game is committed
  here.
- `test-scene` builds the **test scene** ([below](#the-test-scene)): static props to develop and judge lighting
  on, one Blender file per prop in the directory.
- `test-kit` builds the **mini golf test kit** ([below](#the-test-kit)): pieces of a course with their collision,
  one Blender file per piece in the directory.
- `light-reference` renders in Blender, with Cycles, what the light test demo captured, and compares each render
  with the demo's frame ([rendering.md](architecture/rendering.md#light-test)); `--models` names the directory of
  the models' Blender files (`<model>.blend`, the test scene's).
- `steadiness` needs no Blender: it measures how much a run of frames captured from a demo varies where nothing
  should, the light test's `--capture-run` writing such runs ([rendering.md](architecture/rendering.md#steadiness)).
- `ltc-fit` needs no Blender: it fits the area lights' tables to the lighting's BRDF and writes them into the
  directory, `crates/fresnel_render/src/ltc` of the engine, to commit; run it whenever the lighting's BRDF changes
  ([rendering.md](architecture/rendering.md#lighting-pass)).
- **Blender** is the executable `--blender` names, else the one the `FRESNEL_BLENDER` environment variable names,
  else `blender` on the PATH. On Windows, Steam installs it in
  `C:\Program Files (x86)\Steam\steamapps\common\Blender\blender.exe`.
- The Python scripts live in `crates/fresnel_tools/blender/` and are embedded in the tool: nothing is installed in
  Blender, and Blender starts from its factory settings, without the user's add-ons or preferences. The shapes and
  materials the test content shares are a module, `primitives.py`, written next to the script Blender runs.
- Progress and problems reported by the script go to the log; Blender's own output shows with
  `FRESNEL_LOG=debug`.
- Duration: 11 minutes for the test model at 128 pixels per meter (8 directions, 40 frames, on the CPU), 2.5 times
  what rendering at the packed size took ([performance.md](performance.md#supersampled-sprite-renders-92-december-2026)).
- An output directory rendered again keeps files the new render does not write (an animation removed since): the
  description is what lists the frames.

### Model conventions

| Rule | Why |
|---|---|
| The model stands **on the origin**, its feet at z = 0 | The origin is the **anchor**: where the sprite meets the entity's position in the world |
| It **faces −Y**, Blender's *Front* view | Direction 0 must face +Y in the game |
| **One armature** at most | Each action is played on it; several are refused |
| **Each action is one animation**, over its frame range | Set the action's *Manual Frame Range* to the frames of the loop, without the repeated last key |
| Animation names: **lowercase letters, digits, `_`, `-`** | They become directory names, and the names games play them by; others are refused |
| Materials use the **Principled BSDF** | Base color, roughness and metallic are read from it; other materials take defaults, with a warning |
| Emission strength **up to 1** | The emission layer is clamped to 1: it gives the color, the game sets the brightness (`emission_nits`, [rendering.md](architecture/rendering.md#lighting)) |
| What must not collide goes in a **`Decor`** collection; what collides unseen, in a **`Collision`** collection | Everything else rendered collides ([Collision](#collision)), and, in a static model, casts its shadows through its mesh unless its pack settings say otherwise ([Shadow mesh](#shadow-mesh)) |
| A collided face's **material names its surface**, up to the first dot: `felt`, `felt.worn` | The game lists its surfaces; a material it does not list is refused |

A model without armature or action (a crate, a tree) gives one animation, `static`, of one frame, seen from every
direction: games play it as `PackedSprite::STATIC_ANIMATION`. Cameras and lights of the file are ignored. The frame rate is the file's (*Output Properties › Frame Rate*).

### Tiles

Implemented ([issue #226](https://github.com/PolyFacto/Fresnel/issues/226)), following
[ADR 0085](decisions/0085-tiles.md). A model laid edge to edge with others of its like, on a grid (a floor's tile, a
lane's piece), follows two rules:

| Rule | Why |
|---|---|
| The model **reaches 5 cm or more beyond its tile** on every side a neighbor stands, its pattern going on | Two sprites drawn at positions between pixels would leave a gap of a pixel between them; how the model ends there does not matter |
| Its pack settings give **its tile**: `tile_m: (2.0, 2.0)`, the sides along X and Y, centered on the origin | `pack` stores what the model shows more than 2 cm beyond its tile 5 cm farther from the camera: it never shows before the neighbor it reaches under |

- **Without `tile_m`**, the faces ending what reaches under a neighbor touch the neighbor's surface at its very
  depth, and win a pixel here and there, depths being compressed ([GPU compression](#gpu-compression)): dotted
  lines of wrong normals along the seams, faint in the picture, plain in the **Normal** debug view and in a polished
  floor's reflections.
- **Only the depth layers change**, at packing: a model given its tile is packed again, not rendered again. `pack`
  logs the tile it packs for.
- **Where there is no neighbor** (a floor's outer edge), what reaches beyond the tile shows, 5 cm deeper than
  modeled: its last 3 cm.
- A tile is a rectangle along the model's axes. A decal's image has none: `tile_m` is ignored for it.

### How it renders

- Cycles on the CPU, 64 samples per packed pixel for a smooth ambient occlusion (16 per rendered pixel); no
  denoising, no light bounces.
- An orthographic camera at the project's angle, framing `pixels_per_meter` pixels per meter; the **model turns**
  in front of it, so that normals are in the world's space for each heading.
- **Supersampled, one surface per rendered pixel** ([ADR 0049](decisions/0049-supersampled-sprite-renders.md)):
  frames are rendered twice as large as they are packed, and every sample of a rendered pixel lands at its center,
  so each rendered pixel is wholly the model or wholly empty, with the normal, depth and material of one surface.
  The packer averages each 2 × 2 rendered pixels into one, each layer as what it means: edges **inside** the model
  (a pillar's flutes, the joints of a floor, a barrel's staves) are smoothed in every layer, so that they stay
  steady as the camera moves; the **silhouette** stays sharp, a pixel being covered where the model covers at
  least half of it. A G-buffer cannot blend a silhouette with empty space; the engine smooths silhouettes after
  lighting.
- One square frame size per model, large enough for every direction and frame, with the anchor at its center.
- **The back depth** comes from a second scene sharing the model, rendered with the first: an orthographic camera
  as far from the anchor on the other side, facing it (from below the horizon), one sample per rendered pixel,
  every surface opaque. The nearest surface it sees is the farthest along the main camera's view; its image,
  mirrored left to right, gives the `back_depth` layer. Hollow shapes count as filled from their front to their
  back. One sample without light against the main render's 16: 3 to 5 % more time (the pillar 45.3 s then 46.7 s,
  a barrel 7.4 s then 7.7 s). Where the front shows an object casting through the [shadow mesh](#shadow-mesh), the
  back depth is the depth itself: no thickness, so that it casts no shadow on the screen as well.
- **Deterministic**: the images carry no metadata (date, render time, the model's path), so a model rendered again
  gives the same bytes, and only what changed looks changed.

### Decals

Implemented ([issue #102](https://github.com/PolyFacto/Fresnel/issues/102),
[ADR 0081](decisions/0081-deferred-decals.md)). A decal's image (a scorch mark, a crack, a puddle) is a model of its
own whose pack settings say `decal: true`: `PackSettings(decal: true)`, in `<model>.pack.ron`.

- **In Blender**: a plane (or several) lying at z = 0 around the origin, its extent the decal's size in meters, its
  image's top towards +Y. Its material is a Principled BSDF as any model's: base color, roughness, metallic, a normal
  map or a bump for the relief, emission, and **Alpha** for the coverage, graded (a scorch fading at its edges).
- **`render`** renders it from straight above, one direction whatever the settings say, at the project's pixels per
  meter, supersampled. The albedo's alpha is the coverage times the material's Alpha, read from a pass of its own,
  while the surface renders opaque. Every layer is rendered (the normals in the decal's space, Z up out of the
  plane; the depth and back depth flat). Nothing of it collides nor casts a shadow. A decal's model with animations
  is refused.
- **`pack`** packs it as a sprite, its albedo's alpha **graded**, averaged over each pixel, not cut at one half. The
  description records `decal: true`, and `flattens: true` if its pack settings say so.
- **Laid over the relief, or flattening it**: a decal's relief is laid over the surface's, so that a scorch mark
  keeps the grain of the stone under it. Still water does not: `PackSettings(decal: true, flattens: true)` makes the
  decal's normals stand on its own plane, whatever lies under it, where it covers. A puddle needs it to mirror what
  stands around it: over a bumpy floor's relief, its reflection blurs away
  ([rendering.md](architecture/rendering.md#reflections)). Changing it needs `pack` again, not `render`.
- **The engine** draws it with the `Decal` component only ([rendering.md](architecture/rendering.md#decals)): an
  `AnimatedSprite` showing it draws nothing, with a warning, and the reverse.

### The test scene

Built by `fresnel_tools test-scene <directory>` ([issue #75](https://github.com/PolyFacto/Fresnel/issues/75)),
from primitives, by `crates/fresnel_tools/blender/test_scene.py`: content to develop lighting on, without any art
of a game in the repository. Each prop is its own Blender file, `<prop>.blend`, since `render` renders a whole file
as one model; each is static.

| Prop | Shows | Rendered (128 px/m, 8 directions) |
|---|---|---|
| `ground` | A 2 × 2 m tile of rough stone flags with sunken joints, each flag of its own shade | 384 × 384 px |
| `pillar` | A 2.9 m stone column: fluted shaft (normals, ambient occlusion), chipped plinth, bumped grain | 764 × 764 px |
| `brazier` | A worn metal bowl on a tripod, glowing embers and flames (emission); the flames in `Decor`, so that a fire's light amid them is not closed in by the shadow mesh | 386 × 386 px |
| `ball` | A ball of polished metal (roughness 0.1) on a stone pedestal | 336 × 336 px |
| `barrel` | Wooden staves of varied shades, worn metal hoops with rust: roughness and metal varying over one surface | 260 × 260 px |
| `wall` | A 4 × 2.5 m wall of matte grey plaster (roughness 0.9), 20 cm thick: a plain surface for the [light test](architecture/rendering.md#light-test) to show falloff and shadows on | 822 × 822 px |
| `slab` | A 2.4 × 2 m slab of polished dark stone (roughness 0.1, no metal), 6 cm thick: a flat mirror for the [reflections](architecture/rendering.md#reflections) of what stands on and behind it | 404 × 404 px |
| `orb` | A 24 cm ball of light, the showcase's projectile: emission alone, white at its heart and blue at its rim; centered on the origin, not standing on it, since it flies | 112 × 112 px |
| `scorch` | A [decal](#decals)'s image, a scorch mark 2.4 m wide: charred black at its heart, soot towards a ragged edge fading out, matte, a few embers glowing; its pack settings, `scorch.pack.ron`, written next to it, say `decal: true` | 438 × 438 px, from above |
| `puddle` | A [decal](#decals)'s image, a puddle of still water on a 2.2 m square: dark, smooth (roughness 0.04), flat, of a ragged oval outline; laid with little of its color, it keeps the floor's and brings its smoothness and flat normal, glossy under the lights; `puddle.pack.ron` says `decal: true, flattens: true`: it levels the flags' relief under it, and mirrors what stands around it | 402 × 402 px, from above |

The demos render them, and the test model, at 128 pixels per meter (`examples/test_content/project.ron`), twice
the default: the test scene's camera shows about 100 pixels per meter at 1080p, so that sprites are drawn a little
smaller than rendered, sharp, instead of stretched (at 64 px/m, the brazier's legs were a pixel wide and broke up
as the camera moved, [issue #91](https://github.com/PolyFacto/Fresnel/issues/91)).

- **The ground tiles seamlessly**: its stones repeat every 2 m, their grain too (a noise taken on a torus), and
  tiles placed on a 2 m grid continue each other. Each tile reaches 5 cm under its neighbors (about 6 pixels), so
  that no gap shows between tiles drawn at positions between pixels: what overlaps is the same stone in both, and
  its pack settings, `ground.pack.ron`, written next to it, give its [tile](#tiles) (`tile_m: (2.0, 2.0)`), which
  keeps it behind the neighbor. The tile's edges cut through flags, never along a joint, whose ambient occlusion would change where its other side
  is missing. A floor tiled from it shows no seam (checked on the albedo, normal and ORM layers). The faces its cut
  leaves on its sides are flat: at the floor's outer edge, two tiles' sides overlap at the same depth and must agree,
  or they show a speckled notch at each joint ([issue #96](https://github.com/PolyFacto/Fresnel/issues/96)). Every
  boolean cut of the test scene's props leaves flat faces, the pillar's chipped plinth included.
- **Worn metal** turns to rust in patches: no longer metal there, and rougher. Fire is emissive only (black albedo).
- Rendering the five props takes about 40 s, packing them about 10 s. Their ORM layer compresses less well than
  the test model's: PSNR 39.6 dB for the barrel and 41.6 dB for the brazier (fine grain of roughness, thin parts),
  50 to 52 dB for the others; to be judged under lighting.
- The commands that render and pack them are at the top of the demos using them (`examples/test_scene/main.rs`,
  `examples/showcase/main.rs` for the orb, `examples/light_test/main.rs` for the wall, `examples/decals/main.rs` for
  the scorch, `examples/minigolf_hole/main.rs` for the puddle).

### Collision

Implemented ([issue #115](https://github.com/PolyFacto/Fresnel/issues/115)), following
[ADR 0056](decisions/0056-collisions-v1-rolling-sphere-and-blender-collision.md) and
[ADR 0057](decisions/0057-collision-file-and-turned-pieces.md). The geometry the ball rolls on comes from the same
Blender file as the sprite, so that what the player sees is what the ball meets.

- **What collides**: every object Blender renders (meshes, curves, surfaces, metaballs, text), except those of the
  `Decor` collection (a torch's flame, a flag, the part of a tile reaching under its neighbor), plus the objects
  of the `Collision` collection, which are hidden from the render (a simple box standing for a detailed post).
  Collections inside them count as part of them; an object in both is refused. A model where nothing collides (a
  character, the ball) exports nothing.
- **Surfaces**: a collided face's surface is its material's name up to the first dot (`felt.tee` is felt), so that
  several looks share a surface. The game lists its surfaces in `content/physics/surfaces.ron`, or the file
  `--surfaces` names, each with the values the ball rolls on it with
  ([physics.md](architecture/physics.md#the-ball)), coefficients without unit:

  ```ron
  Surfaces([
      // sliding friction: how hard it brakes a skidding ball, and turns its skid into a roll (0: ice);
      // rolling resistance: the force slowing a rolling ball, as a share of its weight; a slope steeper than it
      //   keeps the ball rolling down;
      // restitution: the share of its speed into the surface a ball keeps when it bounces, from 0 to 1.
      (name: "felt", sliding_friction: 0.3, rolling_resistance: 0.065, restitution: 0.3),
      (name: "wood", sliding_friction: 0.25, rolling_resistance: 0.04, restitution: 0.7),
      (name: "stone", sliding_friction: 0.4, rolling_resistance: 0.04, restitution: 0.5),
  ])
  ```

  Names are lowercase letters, digits, `_` and `-`, each once; every value is given, in its range. A face without material, or of a surface the list
  does not hold, refuses the render, every such face named by its object and material. Without the default list
  (content that is not a game's, such as the test scene), the render exports no collision, with a warning; a list
  `--surfaces` names must exist.
- **Export**: the render script writes each collided object's triangles as Blender evaluates them (modifiers and
  transforms applied), in the model's space, before the render changes anything; the tool checks and fixes them:
  corners closer than 0.1 mm welded, triangles of less than 0.01 mm² dropped (the slivers Blender's booleans leave
  along the edges they split), each connected surface wound one way, outwards for a closed solid, upwards for an
  open one. Slivers are dropped once the surfaces are wound: they are what links the faces on each side of a split
  edge. It writes `collision.fcol` into the rendered directory, next to `sprite.ron`, and logs a summary: `collision:
  164 triangles, 84 vertices, of stone, felt, wood; 16 degenerate triangle(s) dropped, 0 turned to agree with their
  neighbors` (the test kit's cup). Above 1,000 triangles a warning suggests a simpler `Collision` stand-in.
- **Pack** carries `collision.fcol` into the packed sprite, unchanged, and removes it from a packed sprite whose
  model no longer collides. The engine loads it as a `CollisionMesh` asset, reloaded when it changes
  ([assets.md](architecture/assets.md#collision)), placed by the `StaticCollider` component and baked with the
  other pieces into the level's static world ([physics.md](architecture/physics.md#the-static-world)).
- **Pieces meet exactly**, as their sprites already must: the bake welds the vertices of neighbors closer than half
  a millimeter and splits an edge where a neighbor's vertex lies on it, so that pieces need not cut their shared
  edges alike. Pieces are modeled as solids: where two meet, their ends pressed together are left out of the bake.
- **Deterministic**: the same model gives the same bytes; vertices, triangles and surfaces keep the order Blender
  gives them, objects sorted by name.

#### The `.fcol` format

A `CollisionMesh` (`fresnel_assets`), written by the tool and read by the engine through one definition, little
endian:

| Bytes | Content |
|---|---|
| 0–3 | `FCOL` |
| 4–5 | Version, 1 |
| 6–7 | Surfaces |
| 8–11, 12–15 | Vertices, triangles |
| 16– | Each surface's name: its length in bytes (1 byte), then its UTF-8 text |
| then | Each vertex: x, y, z, three `f32`, in meters, in the model's space (Z up, the model's front towards −Y) |
| then | Each triangle: its three corners (`u32` indices into the vertices), then its surface (`u16`, an index into the surfaces) |

Surfaces are stored by name, not by their place in the game's list: reordering the list changes no file. A file of
another version, or whose counts, names, numbers or indices do not hold together, is refused with the problem
named.

### Shadow mesh

Implemented ([issue #126](https://github.com/PolyFacto/Fresnel/issues/126)), following
[ADR 0061](decisions/0061-shadow-meshes.md); chosen per model since
[issue #134](https://github.com/PolyFacto/Fresnel/issues/134) ([ADR 0073](decisions/0073-shadow-casting-setting.md)).
A **static** model casts its shadows in the game through a 3D shape: exactly, even out of view. Its
[pack settings](#pack-settings)' `shadow` says which:

| `shadow` | Rendered, neither in `Decor` nor in `Collision` | In `Decor` | In `Collision` |
|---|---|---|---|
| `object` (default) | Casts through the shadow mesh | Casts on the screen, through its sprite's thickness | Nothing |
| `collision` | Nothing on the screen: the collision stands for it | Nothing on the screen | Casts through the shadow mesh |
| `screen_space` | Casts on the screen | Casts on the screen | Nothing |

- **`object`** needs nothing set: the collections already tell. Decor is detail, and the post's torch shines from
  inside its lamp, which in the mesh would close its light in.
- **`collision`** suits decor whose shadow should reach far, a tree beside the course: its trunk and foliage in
  `Decor`, a simple stand-in in `Collision`, **a little inside them**: the stand-in's shadow falls on the tree too,
  and would darken its lit side where it stands out. The stand-in collides. A model with nothing in its collision
  is refused.
- **`screen_space`** casts as before shadow meshes.

A model with an armature or animations exports none, whatever its setting (a warning for `collision`): neither its
mesh nor its collision would follow its poses; it casts on the screen.

- **Export**: the render script writes the casting objects' triangles, in the model's space, as Blender evaluates them;
  the tool welds them and drops degenerate ones as it does the collision's, and writes `shadow.fshm` next to
  `sprite.ron`, with a summary: `shadow mesh: 164 triangles, 84 vertices` (the test kit's cup). Above 2,000
  triangles a warning suggests moving detail to `Decor`, or a simpler collision cast with `shadow: collision`: a
  moving light draws the mesh six times a frame. A model rendered again without one loses its former file.
- **The mark**: each material of the model reads a custom property set on the objects the mesh stands for (those it
  holds with `object`, everything rendered with `collision`) into a render pass; where the front shows one, the
  back depth is written as the depth. Both come from the same render: the mark and the mesh always agree. The
  rendered description records the setting (`shadow: collision`), which `pack` checks.
- **Pack** carries `shadow.fshm` into the packed sprite and sets `shadow_mesh: true` in its description; the engine
  loads it as a `ShadowMesh` asset, reloaded when it changes, and any entity drawing the sprite casts it
  ([rendering.md](architecture/rendering.md#shadows)), turned as its sprite shows the model.

#### The `.fshm` format

A `ShadowMesh` (`fresnel_assets`), little endian:

| Bytes | Content |
|---|---|
| 0–3 | `FSHM` |
| 4–5 | Version, 1 |
| 6–7 | 0 |
| 8–11, 12–15 | Vertices, triangles |
| 16– | Each vertex: x, y, z, three `f32`, in meters, in the model's space |
| then | Each triangle: its three corners, `u32` indices into the vertices |

A file of another version, or whose counts, numbers or indices do not hold together (a corner out of range or
repeated, a number not finite, no triangle), is refused with the problem named.

### The test kit

Built by `fresnel_tools test-kit <directory>` ([issue #115](https://github.com/PolyFacto/Fresnel/issues/115)), from
primitives, by `crates/fresnel_tools/blender/test_kit.py`: the pieces of a mini golf course with their collision,
so that the engine's demos assemble holes without any art of a game. Each piece is a 1 m tile standing on its
center: a 10 cm stone base with felt on top, its lane running from −Y to +Y between 8 cm wooden rails; pieces meet
exactly at their tile's edges. Each reaches 5 cm under its neighbors, in `Decor`, falling 1 cm towards its end so
that it stays under a neighbor sloping down: no gap shows between their sprites, and no seam. That part keeps the
normals it had before it fell, the flat lane's: on the joint the two sprites lie at the same depth and each shows
the other's edge every other pixel, which a tilted normal turned into a dotted line under a near light ([#121](https://github.com/PolyFacto/Fresnel/issues/121)).

| Piece | Shows | Collision (triangles) |
|---|---|---|
| `straight` | A straight lane | 36 |
| `start` | A straight lane with a blue tee mat, material `felt.tee`: felt for the ball | 52 |
| `end` | A lane closed by a rail at +Y | 70 |
| `turn` | A quarter turn, in from −Y, out to +X, its outer corner cut by a rail at 45° | 74 |
| `slope` | A lane rising 10 cm from −Y to +Y | 36 |
| `ramp` | A wooden kicker across the lane, rising to 4 cm then dropping: a jump | 46 |
| `cup` | The cup, a 108 mm hole 8 cm deep, its walls stone, and its flag in `Decor` | 164 |
| `post` | A stone lantern post in the middle of the lane, in `Decor`; a box around it in `Collision` | 48 |

Each piece's shadow mesh is its collision without the `Collision` collection: the same triangles, but the post's,
36, its base without the box. Surfaces: felt, wood and stone (`examples/minigolf_kit/content/physics/surfaces.ron`). Pieces turn by quarter turns
in a scene (the `Turn` component, [scenes.md](architecture/scenes.md#the-engines-components)), their sprite and
collision together. Rendering the eight pieces takes about a minute (128 px/m, 8 directions), packing them about
30 s; the commands are at the top of the demo assembling a hole from them, `examples/minigolf_kit/main.rs`, which
draws each piece's collision over its sprite, colored by surface, and a shot's path over the hole's static world.
The physics' tests keep the pieces' collision files as Blender exported them (`crates/fresnel_physics/tests/kit`):
built and rendered again, they are copied there from `target/minigolf_kit/content/sprites/<piece>/collision.fcol`.
Each piece is written with its [pack settings](#pack-settings), `<piece>.pack.ron`: **4 directions**, since pieces
turn by quarter turns only, where the project renders 8; half the frames, half the memory; and its **[tile](#tiles)**
of 1 m (`tile_m`), which keeps what it reaches under a neighbor behind it: the fall alone left a dotted column on a
lane's side at every joint ([issue #226](https://github.com/PolyFacto/Fresnel/issues/226)).

Beside the pieces, the kit builds a **`tree`**, a fir to place beside a course: its trunk and three cones of foliage
in `Decor`, the same shapes 2 cm inside them in `Collision`, and `shadow: collision` in its pack settings
([Shadow mesh](#shadow-mesh)): the lights around it throw its shadow far across the lanes, out of view included.

## Rendered sprites: the contract

Whatever tool renders a sprite (the Blender script is the reference, other tools may follow), the packer reads
this. A rendered sprite is a directory holding a description file and the frames:

```text
<sprite>/sprite.ron
<sprite>/<animation>/<layer>/<direction>_<frame>.png    e.g. walk/normal/03_012.png
<sprite>/collision.fcol                                 if the model collides
<sprite>/shadow.fshm                                    if a static model renders what it collides
```

Directions and frames are numbered from 0, padded to 2 and 3 digits. Direction `d` of `N` faces the compass heading
`d × 360° / N`: 0 faces +Y, `N/4` faces +X, like the camera's yaw. Every frame of every layer has the same size.

| Layer | PNG | Content |
|---|---|---|
| `albedo` | RGBA, 8 bits | Base color, sRGB. Alpha is the coverage: 0 or 255, nothing between; graded for a [decal](#decals)'s image |
| `normal` | RGB, 16 bits | World-space normal (Z up), each component mapped from [−1, 1] to [0, 1] |
| `depth` | Gray, 16 bits | Depth along the camera's view, from the anchor's, mapped from `depth_range_m` to [0, 1]: 0 nearest the camera. Empty pixels are 1 |
| `back_depth` | Gray, 16 bits | The farthest surface of the model along the view at the pixel, mapped as `depth`: how far the model reaches behind what the camera sees, for the shadows ([rendering.md](architecture/rendering.md#shadows)). Never nearer than `depth`; equal to it where the front casts through the [shadow mesh](#shadow-mesh). Empty pixels are 1 |
| `orm` | RGB, 8 bits | Red: ambient occlusion (1 = open). Green: roughness. Blue: metallic. glTF's order |
| `emission` | RGB, 8 bits | Emitted color, sRGB, clamped to 1 |

Layers other than `albedo` hold no meaningful value where the albedo's alpha is 0.

The 8-bit layers are written **without dithering** (Blender's `dither_intensity` set to 0): Blender's default adds a
level of noise to about a pixel in ten, which in the emission layer made black surfaces sparkle once multiplied by
their `emission_nits`, in the dark ([issue #121](https://github.com/PolyFacto/Fresnel/issues/121)). Sprites rendered
before that fix must be rendered again.

```ron
// Rendered from `hero.blend` by Fresnel's Blender render script.
RenderedSprite(
    size_px: (472, 472),            // width and height of every frame, as rendered
    anchor_px: (236, 236),          // the anchor, in pixels from the top left corner, at a corner between pixels
    supersampling: 2,               // rendered pixels of a packed pixel, along each side: 1 if left out
    depth_range_m: (-1.82, 1.82),   // meters along the view from the anchor's depth, for the depth layer's 0 and 1
    directions: 8,
    shadow: object,                 // what its pack settings said casts its shadows: `object` if left out
    decal: false,                   // whether it is a decal's image, rendered from above: `false` if left out
    model: "art/hero.blend",        // the model, from the game's root: left out if unknown
    animations: [
        (name: "idle", frames: 24, frames_per_second: 24.0),
        (name: "walk", frames: 16, frames_per_second: 24.0),
    ],
)
```

`fresnel_tools` reads it (`RenderedSprite`, refusing unknown fields) and checks every frame it promises. The model's
path is where `pack` finds the sprite's [pack settings](#pack-settings); a tool that leaves it out has its sprites
packed with the defaults. The
supersampling is a power of two, and the size and the anchor are multiples of it: whole packed pixels. A tool
rendering at the packed size leaves it out; the frames are then packed as they are, each pixel one surface.

## Packing sprites into atlases

Implemented ([issue #59](https://github.com/PolyFacto/Fresnel/issues/59)), following
[ADR 0038](decisions/0038-atlas-packing.md); pages compressed for the GPU since
[issue #62](https://github.com/PolyFacto/Fresnel/issues/62) ([ADR 0041](decisions/0041-gpu-texture-compression.md)),
with mipmaps since [issue #92](https://github.com/PolyFacto/Fresnel/issues/92)
([ADR 0048](decisions/0048-sprite-mipmaps.md)).

```text
fresnel_tools pack <rendered directory> --output <directory> [--project <project.ron>]
```

- `pack` reads the project settings (`project.ron` in the working directory unless `--project` names one) and the
  [pack settings](#pack-settings) of the model the sprite was rendered from, then a rendered sprite
  ([its contract](#rendered-sprites-the-contract)), checks that it was rendered from the directions its settings ask
  for and, if static, casting its shadows as they say, checks every frame it promises (present, a PNG of its layer's format, of the sprite's size), and writes the **packed sprite** into the output
  directory, typically in the game's content: `content/sprites/hero/`. The rendered directory itself is refused as
  output, since its description would be overwritten.
- **Reducing**: frames rendered larger than packed are reduced first, each 2 × 2 rendered pixels into one, as a
  mipmap level is made ([Mipmaps](#mipmaps)): coverage averaged, values averaged over the covered pixels only (colors
  as light, normals as directions). A pixel the model covers at least half of is covered, wholly; the others are
  empty ([ADR 0049](decisions/0049-supersampled-sprite-renders.md)).
- **Trimming**: each frame is cut to the pixels its model covers (the albedo's alpha), the same way in every layer.
  A frame covering nothing takes no room.
- **Layout**: frames are placed tallest first by a skyline packer, with at least 8 empty pixels between two frames
  (two pixels of the smallest mipmap level: filtering reads one beyond an edge, at every level; 4 with one mipmap
  level, 2 without), on 4 × 4 pixel blocks (block compression). The page is as small as the packer can make it, its
  sides multiples of 16 (whole blocks at the smallest level; 8 with one mipmap level, 4 without), up to
  **4096 × 4096 pixels**; frames that do not fit go on further pages.
- **Every layer has the same layout**: a frame lies at the same place in each layer of its page.
- **Mipmaps**: each page of each layer gets two smaller levels, or as many as the sprite's pack settings say
  ([Mipmaps](#mipmaps)).
- **Compression**: each level of each page of each layer is stored as the GPU reads it, and what was lost is
  measured and logged ([GPU compression](#gpu-compression)).
- **Collision**: the rendered sprite's `collision.fcol` is checked and copied as it is
  ([Collision](#collision)); a former one is removed when the model no longer collides. The same for the
  `shadow.fshm` of a [shadow mesh](#shadow-mesh), which the description then names (`shadow_mesh: true`).
- **Deterministic**: the same frames give the same bytes, and a file already holding them is not rewritten, so a
  running game reloads only what changed, and git shows only real changes. Pages of a former, larger pack are
  removed.
- The log sums it up, a line per layer then the whole: `` albedo in BC7 sRGB: 7.79 MiB where rendered pixels take
  23.74 MiB (33%); lost on the covered pixels: PSNR 52.3 dB, 0 pixel(s) changed coverage; on their mipmaps: PSNR
  43.6 dB ``, …, `` packed `target/test_model` into `content/sprites/test_model`: 320 frames on 1 page(s) of
  [(3536, 1760)] px, 6223360 pixels per layer where the frames had 70688000 (9%); 6 files written, 0 unchanged, 0
  former removed, in 44.9 s `` (test model at 128 pixels per meter, release build); the summary also gives the
  directions and the mipmap levels.

### Packed sprites

```text
<sprite>/sprite.ron
<sprite>/<layer>_<page>.ftex   e.g. normal_0.ftex
<sprite>/collision.fcol        if the model collides
<sprite>/shadow.fshm           if the model casts through a shadow mesh
```

Pages are numbered from 0. Each is a `.ftex` file, stored as the GPU reads it, in its layer's
[format](#gpu-compression), with its [mipmaps](#mipmaps). Pixels between frames are transparent in albedo; in the
other layers they hold no meaning (the packer fills them near the model, for filtering and compression).

```ron
// Packed into atlases by `fresnel_tools pack` (docs/asset-pipeline.md).
PackedSprite(
    page_sizes_px: [
        (2652, 536),        // width and height of each page: multiples of 4
    ],
    depth_range_m: (-1.8240887, 1.8240887),
    directions: 8,
    animations: [
        PackedAnimation(
            name: "idle",
            frames_per_second: 24.0,
            frames: [       // direction by direction, then frame by frame
                [
                    PackedFrame(page: 0, position_px: (2304, 108), size_px: (34, 105), anchor_px: (17, 100)),
                    // …
                ],
                // …
            ],
        ),
    ],
)
```

- `position_px`: the frame's top left corner in its page; `size_px`: its width and height, `(0, 0)` for a frame
  where nothing shows.
- `anchor_px`: where the sprite meets its entity's position, in pixels from the frame's top left corner, at a corner
  between pixels. It may lie outside the frame (a model floating above its anchor).
- `model`, after the animations: the model's path from the game's root, as the rendered description gives it
  (`model: Some("art/hero.blend")`), left out when unknown. The engine never reads it; the editor finds the
  sprite's [pack settings](#pack-settings) through it.
- `decals`, after it: whether [decals](architecture/rendering.md#decals) land on the sprite (`decals: Some(false)`),
  as its pack settings said or its model's default; left out by sprites packed before it, which then take decals if
  their one animation is `static`. `decal: true` marks a [decal](#decals)'s image, which records no `decals`, and
  `flattens: true` one flattening what it lies on.
- The type is `PackedSprite` (`fresnel_assets`), refusing unknown fields. The engine loads it as an asset, checking
  it ([assets.md](architecture/assets.md#packed-sprites)), and draws it with the `AnimatedSprite` component
  ([rendering.md](architecture/rendering.md#animated-sprites), [issue #60](https://github.com/PolyFacto/Fresnel/issues/60)):
  every layer of its pages, into the G-buffer ([ADR 0042](decisions/0042-gbuffer-pass.md)). Packing a sprite again into a running
  game's content reloads it, with the `dev` feature.

### Mipmaps

Implemented ([issue #92](https://github.com/PolyFacto/Fresnel/issues/92)), following
[ADR 0048](decisions/0048-sprite-mipmaps.md). Sprites are drawn a little smaller than rendered (about 1.3 texels
per screen pixel at 1080p, 1.8 on the Steam Deck): read at their full size, their detail a texel wide (a pillar's
flutes, a barrel's staves) would shimmer as the camera moves. Each page has **three levels**, the full size, its
half and its quarter, which the engine reads with trilinear filtering at the level the sprite's size on screen asks
for, biased by `MipmapBias` ([rendering.md](architecture/rendering.md#animated-sprites)).

Each level is made from the previous one, two by two pixels, **each layer filtered as what it means**:

| Layer | Filtered |
|---|---|
| `albedo` | Alpha (the coverage) averaged: a pixel is covered by its share. Color averaged over the covered pixels, as linear light |
| `normal` | Averaged as directions over the covered pixels, made unit again |
| `depth`, `back_depth`, `orm` | Averaged over the covered pixels |
| `emission` | Averaged over the covered pixels, as linear light |

- **Over the covered pixels only**, weighted by their coverage: the empty space around the model never blends into
  its edges (no dark or colored fringe, no depth pulled to the far plane).
- **Empty pixels near the model**, up to 4 pixels away, take the values of the nearest covered pixel, at every
  level and in every layer (the albedo's color, not its alpha): filtering at an edge reads only the model's values,
  and each block holding the model's edge is filled whole for compression. Farther pixels stay uniform, which BC7
  encodes fast.
- **Frames never blend**: the 8-pixel gutters keep, at every level, the pixel beyond a frame's edge nearer to that
  frame than to the next.
- **Cost**: a third more memory for the levels, about a sixth more for the gutters: +47% on the test content.
- **Normals lose their spread**: averaged then made unit, a bumpy surface's normals become smooth at the smaller
  levels, so polished metal keeps highlights thinner than a pixel, which still shimmer: specular anti-aliasing
  ([issue #95](https://github.com/PolyFacto/Fresnel/issues/95)) will widen them.
- A sprite's [pack settings](#pack-settings) may give it fewer levels (`mipmaps: 0` for one always seen up close).
  More than two would need frames aligned to wider blocks.

### GPU compression

Implemented ([issue #62](https://github.com/PolyFacto/Fresnel/issues/62)), following
[ADR 0041](decisions/0041-gpu-texture-compression.md). Each layer is stored in the format measurements chose for
it:

| Layer | GPU format | Bytes per pixel (uncompressed on the GPU) | Lost on the test model |
|---|---|---|---|
| `albedo` | BC7, sRGB | 1 (4) | PSNR 47.0 dB, 4 pixels changed coverage |
| `normal` | Two 8-bit channels, octahedral mapping | 2 (8) | mean 0.33°, max 0.9° |
| `depth` | BC4 | 0.5 (2) | mean 0.46 cm, max 5.0 cm |
| `back_depth` | BC4 | 0.5 (2) | mean 0.40 cm, max 5.0 cm |
| `orm` | BC7 | 1 (4) | PSNR 46.0 dB |
| `emission` | BC7, sRGB | 1 (4) | PSNR 74.4 dB |

- **4 times less GPU memory**: 6 bytes per pixel for the six layers instead of 24. The back depth added half a
  byte a pixel, 9 % (the test model: 3.9 MiB more with its mipmaps).
- **Normals** are stored in two values by the **octahedral mapping**, which holds every direction (a surface seen
  from above may face slightly downward). The engine unfolds them (`shaders/octahedral.wgsl`): with `e` the two values,
  `f = 2e − 1`, `n = (f.x, f.y, 1 − |f.x| − |f.y|)`, `t = max(−n.z, 0)`, `n.x −= t × sign(n.x)`,
  `n.y −= t × sign(n.y)` (0 counting as positive), then normalize. BC5 was measured and refused: one pixel in ten
  turned by more than 5°.
- **Depth** precision scales with the sprite's depth range: about 1 cm for a character, ten times more for a sprite
  ten times deeper.
- **Empty pixels** near the model are filled from the nearest covered pixel ([Mipmaps](#mipmaps)), so that a
  block's few values all go to the model.
- **The losses are measured at every pack**, on the pixels the model covers (at least half covered, on the
  mipmaps), and logged per layer, at the full size and on the mipmaps apart: a model that compresses badly shows
  at once. Above about 40 dB, losses of color are hard to see. The mipmaps lose more (the test model's albedo
  43.6 dB, ORM 43.0 dB), at a scale where less detail shows.
- A sprite's [pack settings](#pack-settings) may keep its `albedo`, `orm` or `emission` **uncompressed**: RGBA, 8
  bits a channel (sRGB for colors), 4 bytes per pixel, nothing lost but rounding. Its log line then says so
  (`albedo in RGBA 8 bits sRGB`). Normals are already uncompressed; depths stay in BC4.

#### The `.ftex` format

A `GpuImage` (`fresnel_assets`), written by the packer and read by the engine through one definition:

| Bytes | Content |
|---|---|
| 0–3 | `FTEX` |
| 4–5 | Version, 2 (little endian, like every field) |
| 6–7 | Pixel format: 0 BC7 sRGB, 1 BC7, 2 BC4, 3 RG8, 4 RGBA8 sRGB, 5 RGBA8 |
| 8–11, 12–15 | Width and height of the full size in pixels, multiples of 4 at the smallest level |
| 16–19 | Levels: the full size and its mipmaps, 1 to 13 |
| 20– | Each level after the other from the full size, each half the previous one's sides: its blocks, row of blocks after row of blocks from the top left corner (RG8 and RGBA8: its pixels, row after row) |

A file of another version (version 1 had no levels: pack it again), an unknown format, or levels, a size and data
that do not match is refused with the problem named.

## Points of attention

- **Memory**: 8 directions × animations × layers is a lot of images. Packing keeps about a tenth of the rendered
  pixels (9% for the test model), compression divides their GPU memory by 4, mipmaps add about half back; each
  sprite's [pack settings](#pack-settings) take fewer directions or mipmap levels where it can.
- **Disk**: `.ftex` pages take more room installed than PNG (7.8 MB against 2.1 MB for the test model at 64 pixels
  per meter, before mipmaps added about half), though less to download through Steam (about 0.5 MB): see
  [open-questions.md](open-questions.md).
- **Angle consistency**: changing a game's camera angle means re-rendering its assets (automatic with the script).

## Primitives

Basic primitives (cube, cylinder, sphere, ramp, plane) are generated by the engine for prototyping, see [editor.md](editor.md).
