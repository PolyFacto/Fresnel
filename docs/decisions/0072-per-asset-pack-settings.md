# 0072 — Per-asset pack settings: a file next to the model, found again through the model's path from the game's root

- **Status**: Accepted
- **Date**: 2026-12-12

## Context
Every sprite is rendered and packed the same way: the project's directions ([ADR 0036](0036-project-settings.md)),
three mipmap levels ([ADR 0048](0048-sprite-mipmaps.md)), each layer in the format measurements chose for it
([ADR 0041](0041-gpu-texture-compression.md)). Some sprites need otherwise
([issue #73](https://github.com/PolyFacto/Fresnel/issues/73)): a prop that only turns by quarter turns needs four
directions, not eight; a sprite always seen up close needs fewer mipmap levels; fine text on a sign that BC7 blurs
needs its colors uncompressed. The founder edits these in the editor, not in a text file.

Three questions:

- **Where the settings live.** They describe how a model becomes a sprite, as the project settings do: the tools
  read them, the engine never does.
- **How each tool finds them.** `render` knows the model; `pack` only knows the rendered directory; the editor only
  knows the packed sprite in the content.
- **What can be overridden.** Each override is a format the engine must read, or a constraint of the layout.

## Decision
- **One optional file per model, `<model>.pack.ron`, next to its Blender file** (`hero.blend`, `hero.pack.ron`), in
  the game's repository, never in its content: a mod cannot change how the game's sprites were made. A model without
  the file takes the defaults; a setting the file leaves out takes its default, without a warning (unlike the
  project settings, the defaults are what most sprites want).
- **`PackSettings` (`fresnel_assets`)**: `directions` (the project's when left out, at least 1), `mipmaps` (levels
  after the full size, 0 to 2, 2 by default), `uncompressed` (layers stored uncompressed: `albedo`, `orm`,
  `emission`). Mistakes are reported as the project settings' are: an unknown field or layer with its line and
  column, a value out of range naming its setting. More than two mipmap levels would split pixels of the smallest
  level between frames, which start on 4 × 4 blocks.
- **The model's path is recorded from the game's root**, the directory of its project settings: `render` passes it
  to the Blender script, which writes it into the rendered description (`model: "art/hero.blend"`); `pack` carries it
  into the packed description (`PackedSprite::model`). Both tools take `--project` (`project.ron` in the working
  directory by default): `pack` finds the settings from the rendered sprite's model, the editor from the packed
  sprite's. A path from the root, `/`-separated, is the same on every clone of the repository, unlike an absolute one.
  A model no path leads to from the root (another drive) is rendered with a warning, and its sprite packed with the
  defaults.
- **`render` renders the sprite's directions**; **`pack` refuses a sprite rendered from other directions** than its
  settings (or the project's) ask for, naming the file asking and saying to render it again: changing the count
  never passes unnoticed.
- **Uncompressed colors are RGBA, 8 bits a channel** (`.ftex` formats 4, sRGB, and 5, linear): four times the memory
  of BC7, nothing lost but rounding. Normals are already uncompressed; depths stay BC4, which no sprite has yet shown
  to be too coarse. Slower BC7 encoding is not offered: it gains at most 0.6 dB (ADR 0041).
- **Settings files share their machinery**: `SettingsFile` and `FileSetting` (`fresnel_assets`) read, check and save
  the project settings and the pack settings alike, as written by hand
  ([ADR 0071](0071-project-settings-panel.md)); the editor's settings panel is one, given each file's widgets.
- **The editor edits them from the inspector**: the `AnimatedSprite` section's Pack settings… button opens the
  panel of the sprite's model, the settings left to the project shown as such. Saving writes the file and says what
  it means: pack the sprite again, and render it first if its directions changed. Nothing changes in the editor's
  world, as with the project settings.

## Consequences
- The test kit's pieces, which turn by quarter turns, are rendered from four directions: half the frames, half the
  memory and the render time.
- `pack` needs the project settings, as `render` does: the commands of the demos pass `--project`.
- A sprite packed before this change does not name its model: its settings are edited once it is rendered and packed
  again.
- Moving a packed sprite in the content (the asset explorer, [issue #148](https://github.com/PolyFacto/Fresnel/issues/148))
  does not lose its settings, which the sprite finds through its model; the next `pack` must still be given the new
  output directory.
- The editor gives the commands to run; running the tools from the editor is left for later.

## Rejected alternatives
- **The settings in the content, next to the packed sprite**: the editor would find them at once, but they would
  ship with the game, mods could override them, and `render`, which writes to an intermediate directory, would not
  find the directions.
- **A `--settings <file>` option of `pack`**: a forgotten option packs with the defaults, silently.
- **Copying the settings into the rendered directory**: changing the mipmaps or the formats would mean rendering
  again, up to minutes for an animated character, for a packing choice.
- **Absolute paths to the model**: they name the founder's machine in the game's content, and break on any other.
- **Taking every other direction of a render when fewer are asked for**: it saves a render when the count is halved,
  but makes the rendered directory disagree with what was packed; a render of a static prop takes seconds.
- **A format choice per layer** (`orm: Bc7`, `depth: R16`): a list of the layers to keep uncompressed says the one
  thing sprites have needed, and a layer stays in the format measurement chose for it otherwise.
