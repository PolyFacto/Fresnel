# Assets

> Living document. Crate `fresnel_assets`. Layered virtual file system implemented
> ([issue #54](https://github.com/PolyFacto/Fresnel/issues/54)), following [ADR 0013](../decisions/0013-modding-support.md)
> and [ADR 0033](../decisions/0033-layered-virtual-file-system.md). Loading, hot reload and atlases come with the rest
> of M3 ([roadmap](../roadmap.md)).

## Goals

- Every piece of game content (images, scenes, scripts) is read through one **virtual file system**, never straight
  from the disk.
- Mods can add files or override the game's, without any change to the game's code ([ADR 0013](../decisions/0013-modding-support.md)).
- Content written on Windows works on Linux (and the Steam Deck), and the other way round: a mistake shows on the
  machine where it was made.
- A headless server reads content too: the crate depends on neither rendering nor the platform.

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
- The index is built once: a file **added** to a layer's directory after it was mounted is not seen, and a file
  deleted afterwards fails to read with an error naming its layer. Hot reload
  ([issue #56](https://github.com/PolyFacto/Fresnel/issues/56)) will keep the index up to date while a game runs in
  development.

Scanning costs one directory read per directory of the layer: a few milliseconds for thousands of files.

## Profiling

| Name | Kind | Measures |
|---|---|---|
| `assets.vfs.mount` | Zone | Mounting a layer: scanning its tree and merging it into the index |
| `assets.vfs.read` | Zone | Reading one file, from the index lookup to its last byte |
| `assets.vfs.bytes_read` | Counter | Bytes read from files |

Compiled with the crate's `profiling` feature only ([profiling.md](profiling.md)).

## Verification

- Unit tests: every path rule, joining, case clashes within a directory, and the index's override, hiding and
  listing rules.
- Integration tests (`tests/virtual_file_system.rs`) mount real directories under Cargo's temporary directory:
  override order, listings across layers, existence, exact case on every platform, wrong kinds, files deleted
  after mounting, failed mounts. Names only Linux can create are tested on Linux.
