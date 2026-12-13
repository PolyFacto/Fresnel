# Assets

> Living document. Crate `fresnel_assets`. Layered virtual file system implemented
> ([issue #54](https://github.com/PolyFacto/Fresnel/issues/54)), following [ADR 0013](../decisions/0013-modding-support.md)
> and [ADR 0033](../decisions/0033-layered-virtual-file-system.md). Loading implemented
> ([issue #55](https://github.com/PolyFacto/Fresnel/issues/55)), following [ADR 0034](../decisions/0034-asset-loading.md).
> Hot reload implemented ([issue #56](https://github.com/PolyFacto/Fresnel/issues/56)), following
> [ADR 0035](../decisions/0035-hot-reload.md). The crate also reads a game's project settings
> ([asset-pipeline.md](../asset-pipeline.md#project-settings), [ADR 0036](../decisions/0036-project-settings.md)),
> and each sprite's pack settings ([asset-pipeline.md](../asset-pipeline.md#pack-settings),
> [ADR 0072](../decisions/0072-per-asset-pack-settings.md)).
> It defines the description of sprites packed into atlases, `PackedSprite`
> ([asset-pipeline.md](../asset-pipeline.md#packed-sprites), [ADR 0038](../decisions/0038-atlas-packing.md)), an asset
> since [issue #60](https://github.com/PolyFacto/Fresnel/issues/60) ([ADR 0039](../decisions/0039-animated-sprites.md)).
> Scenes, an asset too, have their own document: [scenes.md](scenes.md) ([ADR 0040](../decisions/0040-scene-files.md)).

## Goals

- Every piece of game content (images, scenes, scripts) is read through one **virtual file system**, never straight
  from the disk.
- Mods can add files or override the game's, without any change to the game's code ([ADR 0013](../decisions/0013-modding-support.md)).
- Content written on Windows works on Linux (and the Steam Deck), and the other way round: a mistake shows on the
  machine where it was made.
- A headless server reads content too: the crate depends on neither rendering nor the platform.
- Loading never blocks a frame: files are read and decoded in the background, and a missing or broken file never
  crashes the game.
- In development builds, a file saved while the game runs reloads its assets in place.

## Usage

```rust
let mut content = VirtualFileSystem::new();
content.mount_directory("base", "content")?;                        // the game's content
content.mount_directory("mod: better swords", "mods/better_swords")?; // a layer on top

let sword = content.read(&VirtualPath::new("items/sword.ron")?)?;      // from the mod if it holds it
let has_music = content.exists(&VirtualPath::new("music")?);
for entry in content.list(&VirtualPath::new("items")?)? {             // every layer, sorted, each entry once
    info!("{} ({:?})", entry.path, entry.kind);
}
```

## Layers

A layer is a directory on disk whose entries appear at the root of the virtual file system. Layers are **mounted in
order**: the game's content first, then each mod in its load order. Packed archives join directories as a kind of
layer with release builds.

- **Files**: a file is read from the **highest** layer that holds its path. Overriding a file means providing one
  at the exact same path, spelled the same way.
- **Directories** merge: listing one gives the entries of every layer, each once, sorted by path (byte order of
  their UTF-8 text, so the same on every machine).
- **A file in one layer, a directory in another**: the upper layer wins, with a warning. A directory hides the
  lower file; a file hides the lower directory and everything in it.
- Layers can only add or override; a mod cannot delete a file of the game. To be added when a game needs it.

The name given to a layer (`base`, a mod's name) only appears in messages: every warning and error says which layer
it comes from.

A file opened from the virtual file system (`VirtualFileSystem::open`) tells where it lies on disk, in the layer that
provides it (`physical_path()`): where a tool writing it back writes (the editor saving a scene).

## Virtual paths

A `VirtualPath` names a file or a directory from the content's root: `sprites/hero/walk.png`. It has **one
spelling**; anything else is refused with a message naming the rule, rather than corrected silently:

| Rule | Refused |
|---|---|
| Names separated by `/` on every platform | `sprites\hero.png` |
| No empty name | `/hero.png`, `sprites/`, `sprites//hero.png` |
| No `.` or `..`: paths are written in full | `./hero.png`, `sprites/../hero.png` |
| No control character, nor one Windows refuses: `< > : " \| ? *` | `what?.png` |
| No name ending with `.` or a space, which Windows drops | `hero.`, `sprites /hero.png` |
| No name Windows reserves for a device, whatever its case and extension | `con`, `nul.png`, `COM1.txt` |

The empty path is the root directory. Any Unicode name passing these rules is accepted (`été/ã.ron`).

### Case

Windows does not tell `Hero.png` from `hero.png`; Linux does. So **a path must match the name on disk exactly,
case included, on every platform**: on Windows too, `hero.png` does not find `Hero.png`. A game that runs on the
founder's Windows machine therefore finds the same files on a player's Linux machine.

This works because each layer is **indexed when it is mounted** (below): lookups compare against the names as the
disk spells them, never through the file system's own, platform-dependent, comparison.

## Index

Mounting a layer scans its directory tree once and merges its entries into an ordered index of every path, which
records for each file the layer it is read from.

- `exists` and `list` read the index only: they never touch the disk and give the same answer on every platform.
  `read` opens the file directly in the layer that provides it.
- A mount is all or nothing: if a directory of the layer cannot be read, the mount fails with the directory's
  path, and the virtual file system stays as it was.
- Entries the content could not name the same way on every platform are **left out of the index with a warning**
  naming the file on disk, and the game runs on:
  - names breaking a rule of the table above (possible on Linux);
  - names that are not valid Unicode;
  - names differing from another of the same directory only by case (`a.png` and `A.png`, possible on Linux):
    both are left out, since keeping either one would make the content differ between platforms;
  - links and anything that is neither a file nor a directory: links are not followed.
- The index is built when a layer is mounted: a file **added** to a layer's directory afterwards is not seen, and a
  file deleted afterwards fails to read with an error naming its layer. In development builds, hot reload
  ([below](#hot-reload)) rebuilds it after the files change.

Scanning costs one directory read per directory of the layer: a few milliseconds for thousands of files.

`open` finds a file in the index and returns a `VirtualFile`: its path, its layer and where it lies on disk, which
no longer needs the virtual file system. It can be read later, on another thread: that is how assets load in the
background. `read` is `open` then `VirtualFile::read`.

## Loading

```rust
let mut textures = Assets::<Texture>::new();            // a resource of the world
let hero = textures.load(&content, &VirtualPath::new("sprites/hero.png")?); // returns at once
world.insert_resource(content);                         // the game's content: assets reload from it
world.insert_resource(textures);
world.spawn((Position::new(at), Sprite::new(hero, size)));  // drawn once loaded

match textures.state(hero) {                            // in a later frame
    Some(LoadState::Ready) => { let texture = textures.get(hero); }
    Some(LoadState::Loading) => {}                      // read and decoded in the background
    Some(LoadState::Failed) | None => {}                // error logged with the path
}
```

- **One store per type**: `Assets<T>` holds every asset of type `T`, each named by a `Handle<T>`, a copyable
  32-bit index that cannot name an asset of another type. Handles stay valid for the whole run: assets are never
  unloaded for now ([ADR 0034](../decisions/0034-asset-loading.md)).
- **Loaders**: a type becomes loadable by implementing `Asset`: `decode(bytes) -> Result<Self, Self::Error>`, run
  on a worker. Textures ([rendering.md](rendering.md#sprites)), packed sprites ([below](#packed-sprites)) and
  scenes ([scenes.md](scenes.md)) are loadable.
- **Paths**: `Assets::path(handle)` gives the path an asset is loaded from (`None` for one made in code): an asset
  naming other files beside it finds them there, as a packed sprite its pages (`VirtualPath::parent`).
- **A path is loaded once**: `load` gives back the handle of a path already asked for, whatever its state.
- **States**: `Loading` from `load` until the update that collects the result, then `Ready` (`get` gives the
  asset) or `Failed`. Assets made in code are `add`ed, ready at once.
- **Failures never crash**. A path no layer holds as a file fails at once, in `load`; a file that cannot be read,
  holds no valid asset, or whose decoder panics fails in the background. Each logs an error naming the virtual
  path and why. A failed asset stays failed until its file changes: hot reload loads it again
  ([below](#hot-reload)).
- **The empty path names no file yet**: what a component added in the editor holds (its blank value) until its
  file is chosen. `load` fails it at once, quietly: no file is opened, no error logged. It keeps the empty path,
  which scene files write back as it was.
- **In the background**: `load` finds the file and queues it. `Assets::update`, once per frame through the
  presentation system `update_assets::<T>` (the renderer adds the textures' one), collects the loads finished
  since the last update, asks to reload the assets whose file changed in the `VirtualFileSystem` resource, then
  starts waiting loads as detached jobs (`JobSystem::spawn`, [jobs.md](jobs.md)), which read the file, decode
  it, and send the result back through a channel. States therefore change only in `update`, at one point of the
  frame. `Assets::pending` counts the loads not collected yet: a loading screen waits until it is zero.
- **The content is a resource**: `update_assets` reads the game's `VirtualFileSystem` from the world. The renderer
  adds an empty one if the game gives none, in which case nothing loads.
- **One load per two workers**, per asset type, at most (one on a single worker): a level asking for hundreds of
  assets keeps half the workers for the frame's own work. The others wait their turn in the store.

### Logs

Each asset's loading time, from the start of its load to the update that collects it, is logged at the debug level
(`` loaded `sprites/hero.png` in 2.1 ms ``). Release builds compile debug logs out. The loads that run together are a **batch**, summed up in one info line
when none is left: `` `Texture` assets: 2 loaded, 0 failed, in 1.6 ms ``. Failures are errors:
`` cannot load `sprites/signpost.png`: `sprites/signpost.png` not found in any layer ``.

### Packed sprites

`PackedSprite`, the description `fresnel_tools pack` writes (`sprite.ron`,
[asset-pipeline.md](../asset-pipeline.md#packed-sprites)), is an asset: `Assets<PackedSprite>` reads it as RON and
**checks** it, so that what draws it can trust every frame it names. A description fails to load, with a
`SpriteProblem` naming what is wrong, when:

| Problem | Message |
|---|---|
| Not RON, a field descriptions do not have, a value of the wrong type | `` line 3, column 5: Unexpected field named `colour`… `` |
| No direction, no animation, a page without pixels | `` `directions` is 0, expected at least 1 `` |
| Two animations of one name | `` two animations are named `walk` `` |
| A frame rate that is not a number above 0 | `` animation `walk` plays at 0 frames per second, expected above 0 `` |
| An animation without frames for every direction, or with a different number of frames in one | `` animation `walk` has 15 frames in direction 3, and 16 in direction 0 `` |
| A frame on a page the sprite lacks, or reaching beyond its page | `` frame 2 of direction 1 of animation `walk` reaches beyond its page `` |

Its pages are textures, loaded by the renderer ([rendering.md](rendering.md#animated-sprites)), from `.ftex` files:
`GpuImage`s, stored as the GPU reads them with their mipmaps ([asset-pipeline.md](../asset-pipeline.md#the-ftex-format),
[ADR 0041](../decisions/0041-gpu-texture-compression.md), [ADR 0048](../decisions/0048-sprite-mipmaps.md)).
`GpuImage::decode` checks the file and refuses it with a `GpuImageProblem` (not a `.ftex` file, another version, an
unknown format, a number of levels out of range, a size or data that do not match its levels).
`fresnel_tools`' tests load the descriptions and pages it writes the same way.

The game's `ProjectSettings` are also a resource of the world, inserted by the game once loaded: the renderer reads
the sprites' pixels per meter from it.

### Collision

`CollisionMesh`, a model's collision geometry exported from Blender (`collision.fcol`, next to its packed sprite,
[asset-pipeline.md](../asset-pipeline.md#collision)), is an asset: `Assets<CollisionMesh>` reads the binary file
through the same definition the tool writes it with ([its format](../asset-pipeline.md#the-fcol-format)) and
**checks** it, so that the physics can trust every index: its vertices, in the model's space, its triangles, each
with its surface, and its surfaces by name. A file fails to load, with a `CollisionProblem` naming what is wrong,
when:

| Problem | Message |
|---|---|
| Not a collision file, another version | `` a `.fcol` file of version 2, where this build reads version 1: render the model again `` |
| A length that does not match the counts of its header | `` 120 bytes, where the header announces 164 `` |
| No triangle | `no triangle` |
| A surface name that is not one, or named twice | `` surface `Felt`: names hold lowercase letters, digits, `_` and `-` only `` |
| A vertex that is not a finite position | `vertex 12 is not a finite position` |
| A triangle naming a vertex or a surface the mesh lacks, or a vertex twice | `` triangle 3 names vertex 40, past the mesh's `` |

`Surfaces`, the game's surfaces and their values (`content/physics/surfaces.ron`,
[asset-pipeline.md](../asset-pipeline.md#collision)), is an asset too, read as RON and checked (at least one
surface, valid names, each once, every value given and in its range, no unknown field: `SurfacesProblem`): the tool
checks exported faces against it, and the ball rolls on each surface with its values
([physics.md](physics.md#the-ball)).

The game's data files (the surfaces, the ball's `BallSettings`) are read with `decode_ron`, which places a RON
problem in the text (`RonProblem`: line, column, message), and checked with `check_ranges`, which names the first
number out of its `ValueRange` (`OutOfRange`: `` `restitution` must be from 0 to 1 ``).

The `StaticCollider` component (`fresnel_physics`) holds a collision mesh's handle. `fresnel_physics::add_static_world`
updates `Assets<CollisionMesh>` once per frame (`update_assets::<CollisionMesh>`, through `add_collision_meshes`,
which the editor calls alone), which reloads a mesh when its file changes with the `dev` feature, and bakes the static
world again with it ([physics.md](physics.md#the-static-world)).

### Shadow meshes

`ShadowMesh`, the triangles a static model casts its shadows through (`shadow.fshm`, next to its packed sprite,
which then says `shadow_mesh: true`; [asset-pipeline.md](../asset-pipeline.md#shadow-mesh),
[ADR 0061](../decisions/0061-shadow-meshes.md)), is an asset: `Assets<ShadowMesh>` reads the binary file through the
same definition the tool writes it with ([its format](../asset-pipeline.md#the-fshm-format)), sharing its readers
of numbers with `.fcol`, and **checks** it: a file fails to load, with a `ShadowMeshProblem`, when it is not a
shadow mesh file or of another version, its length does not match its header, it holds no triangle, a vertex is not
a finite position, or a triangle names a vertex the mesh lacks, or one twice. The renderer loads it with the
sprite's pages, reloads it with them, and casts it ([rendering.md](rendering.md#shadows)).

## Hot reload

In development builds (`dev` feature of `fresnel_assets`, turned on by `fresnel_platform`'s and `fresnel_render`'s),
saving a file while the game runs reloads the assets read from it: re-export from Blender, look at the game.
Release builds compile no file watching ([ADR 0032](../decisions/0032-image-decoding-file-watching-texture-compression.md),
[ADR 0035](../decisions/0035-hot-reload.md)).

- **Watching**: the `ContentWatcher` resource watches the directory of each layer of the `VirtualFileSystem`
  resource, through `notify` (the system's own notifications: ReadDirectoryChangesW, inotify). Its system,
  `watch_content`, runs each frame before the textures' update; layers mounted later are watched from the next
  frame. The windowed runner adds both: games write no code for it. If the system refuses to watch, a warning
  says so and the game runs on without hot reload.
- **Bursts**: changes are gathered until none came for **200 ms**, then handled at once, so an export writing many
  files reloads each asset once. Reading files (loading assets) is not a change.
- **Rescan**: after a burst, every layer is scanned again and the index rebuilt (`VirtualFileSystem::refresh`, a
  few milliseconds for thousands of files). A file changed if it was added, removed, read from another layer than
  before (an override added or removed), or touched in the layer it is read from; a file touched under a mod's
  override changes nothing. The log says which: `` hot reload: changed `sprites/hero.png` ``. If a directory
  cannot be read, nothing changes and the next change tries again.
- **Reload**: each `Assets<T>` loads the assets at the changed paths again, at its next update, in the background,
  through the same loader. **Handles stay valid.** A ready asset keeps its previous version until the new one is
  decoded (`` reloaded `sprites/hero.png` in 2.0 ms ``, at the info level), and **keeps it for good if the new one
  fails**: `` cannot reload `sprites/hero.png`: not a valid image…; it stays as it was ``. A failed asset —
  a file missing at first included — becomes ready once its file loads. When a file changes again before its
  reload finishes, only the latest load counts.
- **Copies**: `Assets::reloaded` lists the handles whose content a reload replaced, in order. The renderer copies
  each again to the GPU, under the same handle ([rendering.md](rendering.md#sprites)).

A file read while being written fails to decode: the previous version stays, and the end of the write reloads it.

### Changing the content from a tool

Tools of development builds (the editor's [content browser](../editor.md#content-browser)) change the content
through the virtual file system, which scans the layers again at once and records what moved
([ADR 0074](../decisions/0074-content-browser.md)):

- **`create_file`, `create_directory`**: a new entry goes into the top layer holding its directory (or the nearest
  of its ancestors). An entry already there, or one whose name differs only by case, is refused.
- **`move_entry`, `copy_entry`, `remove_entry`**: an entry is changed in **every layer holding it**, never carried
  from one layer to another: an override moves with the file it overrides, and nothing is left behind in a lower
  layer to show again at the old path. A move failing in one layer is undone in the others. Moving or copying an
  entry into itself is refused.
- **Assets follow moves**: each `Assets<T>` gives the assets loaded from inside a moved entry their new paths, under
  the **same handles**, at its next update. What names them by handle (a scene's entities) names the new paths when
  saved; nothing loads twice. `VirtualPath::moved` gives a path's place after a move, `is_within` whether it lies
  inside another.
- `physical_paths` gives where an entry lies on disk, in each layer holding it.

## Profiling

| Name | Kind | Measures |
|---|---|---|
| `assets.vfs.mount` | Zone | Mounting a layer: scanning its tree and merging it into the index |
| `assets.vfs.refresh` | Zone | With the `dev` feature: scanning every layer again after a burst of changes, and finding the files that changed |
| `assets.vfs.read` | Zone | Reading one file, from opening it to its last byte |
| `assets.vfs.bytes_read` | Counter | Bytes read from files |
| `assets.load` | Zone, on a worker | Loading one asset in the background: reading its file and decoding it |
| `assets.loaded` | Counter | Assets that became ready in the frame |
| `assets.failed` | Counter | Assets that failed to load in the frame |
| `assets.load_ns` | Counter | Loading time of the assets that became ready in the frame, summed: from the start of each load to the update that collected it |

Compiled with the crate's `profiling` feature only ([profiling.md](profiling.md)).

## Verification

- Unit tests: every path rule, joining, case clashes within a directory, and the index's override, hiding and
  listing rules.
- Integration tests (`tests/assets/`) mount real directories under Cargo's temporary directory:
  - virtual file system: override order, listings across layers, existence, exact case on every platform, wrong
    kinds, files deleted after mounting, failed mounts. Names only Linux can create are tested on Linux;
  - loading: an asset loading until an update collects it, then ready; a path loaded once, while loading and once
    ready; missing paths and directories failing at once; invalid content and panicking decoders failing without
    stopping other loads; files deleted before they are read; failed assets staying failed; 200 loads on a single
    worker, more than the job system's queue for outside threads holds; assets added in code.
- Hot reload (`dev` feature): bursts and the events that change content (unit tests, with chosen instants, so
  they never depend on timing); finding changed files between two indexes, and placing a file on disk in a layer;
  integration tests: a changed file reloading under the same handle, the previous version kept while reloading and
  after a failed reload (invalid content, panicking decoder, deleted file), a failed asset loading once fixed, a
  missing file appearing in a new directory, a file touched under an override changing nothing until revealed,
  overlapping reloads, several changes between two updates, and the real watcher seeing a file overwritten (bounded
  wait of 10 s).
- Project settings: every setting read, angles converted to radians, the defaults, settings left out named,
  misspelled settings, wrong types, duplicates and text that is not RON refused with their line, values out of
  range refused naming the setting (unit tests); a file read from disk, a missing file and an invalid one naming
  the file (integration tests).
- Packed sprites: a valid description loading as written, text that is no description refused with its line, and
  each check of the table above (unit tests); the path of a loaded asset, of a failed one, none for one made in
  code, and the parent of a path (unit and integration tests).
- Texture decoding is tested in `fresnel_render` ([rendering.md](rendering.md#verification)); the sprite demo loads
  its textures from PNG files, one of them missing on purpose, and the animated sprite demo a packed sprite.
