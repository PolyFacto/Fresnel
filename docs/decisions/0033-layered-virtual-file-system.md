# 0033 — Layered virtual file system: one spelling per path, exact case on every platform, layers indexed when mounted

- **Status**: Accepted
- **Date**: 2026-12-09

## Context
[ADR 0013](0013-modding-support.md) decided that game content is read through a layered virtual file system, so mods
can add or override files ([issue #54](https://github.com/PolyFacto/Fresnel/issues/54)). Every asset of M3 (loading,
hot reload, scenes, project settings) reads through it.

Games ship on Windows and Linux, the Steam Deck included ([ADR 0008](0008-platforms.md)). The two disagree on file
names: Windows ignores case (`Hero.png` and `hero.png` are the same file) and refuses some names (`what?.png`, `nul`,
a trailing dot); Linux accepts all of them and tells cases apart. Content is written on Windows by the founder, and
by modders on either system. A path that works where it is written must work everywhere.

## Decision
- **Virtual paths have one spelling.** Names separated by `/`, written from the content's root, with no empty name,
  `.` or `..`. Names Windows cannot hold are refused on every platform. A path breaking a rule is refused, never
  corrected, so a file is never known under two spellings.
- **A path matches a name on disk exactly, case included, on every platform.** On Windows too, `hero.png` does not
  find `Hero.png`: a case mistake shows on the machine where it was made, not on a player's Linux machine.
- **Each layer is scanned once, when it is mounted**, into an ordered index of every path and the layer providing
  each file. Lookups compare against the names as the disk spells them, so exact case costs nothing more.
  Existence tests and listings never touch the disk. Reading opens the file in its layer.
- **Content that would differ between platforms is left out with a warning, never a crash**: names breaking a rule
  (possible on Linux), names that are not Unicode, names differing from another of the same directory only by case
  (both left out), links.
- **Override rules**: a file is read from the highest layer that holds it. Directories merge. When a path is a file
  in one layer and a directory in another, the upper layer wins, with a warning. Layers cannot delete files for now.
- **Directories on disk only**: packed archives become another kind of layer with release builds.
- **No dependency**: the standard library reads directories on both platforms.

## Consequences
- Content written on Windows behaves the same on Linux. Mods made on Linux with names Windows cannot hold show
  warnings instead of failing on Windows players' machines.
- The founder must spell paths exactly as the files are named. A wrong case gives a "not found" error naming the
  path, on every platform.
- A mod overrides a file only by spelling its path exactly as the game does: `hero.png` does not override `Hero.png`.
- Mounting costs one directory read per directory of the layer (a few milliseconds for thousands of files), and
  the index holds one entry per file and directory.
- Files added to a layer's directory after it was mounted are not seen until the index is updated: hot reload
  ([issue #56](https://github.com/PolyFacto/Fresnel/issues/56)) rescans every layer after the file watcher sees changes
  ([ADR 0035](0035-hot-reload.md)).
- Listings come sorted by the byte order of the paths: the same order on every machine, which keeps anything built
  from a listing deterministic.

## Rejected alternatives
- **Case-insensitive lookups everywhere**: Linux would have to scan a directory to find a name in another case, and
  a directory holding `a.png` and `A.png` would be ambiguous. Content would also keep two spellings of the same
  file, which caches and mods would see as two files.
- **Lowercase-only names**: as safe, but would force every file of the founder's content, and of every mod, to be
  renamed, for no gain over exact case.
- **Asking the disk for every lookup, without an index**: on Windows, exact case would need a directory listing
  for every lookup anyway, existence tests would cost a system call each, and listings across layers would read
  every layer's directory each time.
- **Normalizing paths silently** (accepting `\`, `./` or `a//b`): convenient, but a file would have several
  spellings, and a mistake would go unnoticed on one platform and break on another.
