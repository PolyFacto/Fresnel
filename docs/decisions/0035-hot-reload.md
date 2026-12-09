# 0035 — Hot reload: the content as a world resource, a full rescan after each burst of changes, previous versions kept on failure

- **Status**: Accepted
- **Date**: 2026-12-09

## Context
Iterating on art means re-exporting from Blender and looking at the result in the game. Restarting the game for
each export breaks that loop ([issue #56](https://github.com/PolyFacto/Fresnel/issues/56)). File watching through
`notify`, in development builds only, was chosen in [ADR 0032](0032-image-decoding-file-watching-texture-compression.md).
Assets are loaded once per path, in the background, and named by handles valid for the whole run
([ADR 0034](0034-asset-loading.md)); the virtual file system indexes each layer once, when it is mounted
([ADR 0033](0033-layered-virtual-file-system.md)).

Three things were missing: a place where the engine finds the game's content every frame (the virtual file system
was a value the game held), a way to keep the index true to the disk as files appear and disappear, and a way to
replace an asset's content without invalidating its handle.

## Decision
- **The virtual file system is a resource of the world.** `update_assets` reads it, so every asset type reloads
  from it; games load from it in any system. The renderer adds an empty one when the game gives none.
- **Watching is a `ContentWatcher` resource and its `watch_content` system**, compiled with `fresnel_assets`' `dev`
  feature only. The windowed runner adds both with `fresnel_platform`'s `dev` feature (through `fresnel_render`'s),
  before the textures' update, so a change shows in the frame its burst ends. Games write no code for it.
- **Bursts**: changes are gathered until none came for 200 ms, then handled at once: an export writing many files
  reloads each asset once.
- **After a burst, every layer is scanned again** and the index rebuilt (`VirtualFileSystem::refresh`). A file
  changed if it was added, removed, read from another layer than before, or touched in the layer it is read from.
  A file touched under an override changes nothing. The changed paths are appended to a log in the virtual file
  system.
- **Each `Assets<T>` reads the part of the log it has not seen**, at its update, and loads its assets at those
  paths again, through the same loader. A ready asset keeps its previous version until the new one is decoded,
  and keeps it for good if that fails (logged); a failed asset, missing file included, becomes ready once its file
  loads. Each load carries a version: only the result of the latest counts, whatever order loads finish in.
- **What copies assets watches `Assets::reloaded`**, the log of handles whose content a reload replaced: the
  renderer makes a new GPU texture and bind group for each, under the same handle, the previous one freed.
- Reloading itself (versions, the logs, the GPU copies) is compiled in every build: it is small, and it is tested
  without watching real files. Only watching is development-only; without it, the logs stay empty.

## Consequences
- Saving an image or exporting from Blender shows the result in the running game a fifth of a second later.
  Adding a missing file makes its assets appear; a broken export logs an error and leaves the previous art on screen.
- Handles never change: sprites, and anything storing handles, need no update.
- A game must insert its virtual file system into the world. A game that mounts its content and never inserts it
  loads nothing at the next frame: the renderer's empty one has no file.
- Rescanning costs one directory read per directory of every layer, a few milliseconds for thousands of files,
  once per burst, in development builds only. Warnings about skipped entries repeat at each rescan, until fixed.
- The logs only grow, by one entry per changed file or reloaded asset: negligible over a working session, and
  empty in shipped games.
- A file read half-written fails to decode; the previous version stays, and the end of the write, a change too,
  reloads it.
- Other asset types (scenes, #61) reload as soon as they are updated by `update_assets`. Scripts (Luau) will
  reload through the same watcher.

## Rejected alternatives
- **Updating the index entry by entry from the events**: no rescan, but mods make it subtle (a file appearing in
  an upper layer hides the lower one, a directory replacing a file hides everything below), and systems may report
  a new directory without the files written into it at once. A rescan is right by construction.
- **Comparing modification times at each rescan**, events only triggering it: no mapping of events to layers,
  but every mount would read each file's metadata, in release builds too.
- **`notify`'s debouncer crates**: rejected by ADR 0032; the burst logic is a few lines under the engine's control.
- **Writing reloaded textures into their existing GPU texture**: saves an allocation, but only when the size is
  unchanged, which an artist's edit does not guarantee; a new texture handles every case with one path.
- **Swapping a reloaded asset only once nothing reads it** (reference counting, double buffering): assets change
  only in `update_assets`, at one point of the frame, so no system ever sees one change under it.
