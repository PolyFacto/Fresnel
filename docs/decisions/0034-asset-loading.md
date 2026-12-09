# 0034 — Asset loading: typed handles, one store per type, background loads on detached jobs

- **Status**: Accepted
- **Date**: 2026-12-09

## Context
Games read their content through the layered virtual file system ([ADR 0033](0033-layered-virtual-file-system.md)).
Loading it must never block a frame: reading and decoding a texture takes milliseconds, a level holds hundreds
([issue #55](https://github.com/PolyFacto/Fresnel/issues/55)). Sprites named textures by a `TextureId` of a
`Textures` resource that only held textures made in code, so loading files needed a way for a sprite to name a
texture that is not there yet.

The job system ran only work its caller waits for ([ADR 0017](0017-job-system.md)): a load outlives the frame that
asks for it.

## Decision
- **One store per asset type**, the resource `Assets<T>`, and **typed handles** `Handle<T>`: a 32-bit index into
  the store, copyable, which cannot name an asset of another type. A type becomes loadable by implementing the
  `Asset` trait, its loader: one function decoding the bytes of its file.
- **A path is loaded once**: the store keeps the handle of each path asked for, and asking again gives it back,
  whether the asset is loading, ready or failed.
- **Three states**: loading, ready, failed. A failure (file missing, unreadable, invalid, decoder panic) is logged
  with the virtual path and leaves the asset failed; the game runs on. It is not retried: hot reload
  ([issue #56](https://github.com/PolyFacto/Fresnel/issues/56)) loads it again when its file changes.
- **Loading in the background**: the file is found in the index when it is asked for (so a missing file fails
  at once), then read and decoded by a **detached job**, `JobSystem::spawn`, which sends the result back through a
  channel. The store collects results once per frame (`update_assets`), so states change at one point of the
  frame, never in the middle of a system.
- **Detached jobs** join the job system: they own their data (`'static`), nobody waits for them, a panic is logged
  and goes no further, and dropping the pool waits for them.
- **At most one load per two workers, per asset type**, the others waiting in the store: a level's hundreds of
  requests never take every worker from the frame's work, nor fill the job system's queue for outside threads (64
  slots).
- **Assets are never unloaded** for now: handles stay valid for the whole run, with no reference counting.
- **Textures are the first asset type**: `Textures` and `TextureId` give way to `Assets<Texture>` and
  `Handle<Texture>`, for files and for textures made in code alike (`Assets::add`). PNG files of any color type and
  bit depth become 8-bit sRGB RGBA ([ADR 0032](0032-image-decoding-file-watching-texture-compression.md)). A sprite
  is not drawn while its texture loads; once it failed, it shows the engine's magenta and black checkerboard.

## Consequences
- Games ask for an asset by path and use its handle at once; nothing waits. Systems that need an asset's content
  check its state, or read it with `Assets::get`, which gives nothing until it is ready.
- A level's assets appear over a few frames after they are asked for. A loading screen waits until their states
  are no longer loading.
- A failed texture shows in the game instead of an invisible sprite, so missing art is seen at once.
- Loading time is measured: per asset (debug log, `assets.load_ns` counter) and per batch of loads (one info log
  line).
- A worker reading a file blocks on the disk for that time. With at most half the workers loading, the frame
  keeps the others; job priorities would let loads use idle workers only (later, if measurements ask for it).
- Memory only grows: unloading (streaming, level changes) needs reference counting or explicit release, and a way
  to reuse handles safely (generations). To be decided with the first game that needs it.
- Hot reload (#56) replaces a ready asset's content in place: its handle, and every sprite using it, stay valid.

## Rejected alternatives
- **Reference-counted handles** (freeing an asset when its last handle drops): handles stop being plain copyable
  values, every copy costs an atomic operation, and nothing needs freeing yet.
- **A dedicated loading thread**: simpler shutdown, but one thread decodes everything one file after the other,
  while the job system already spreads work over every core.
- **Assets made ready as soon as their job finishes** (a shared slot per asset): states would change in the middle
  of a frame, between two systems reading them.
- **Keeping `Textures` and a separate loader filling it**: two ways to hold textures, and sprites could not name a
  texture still loading.
- **A placeholder while loading**: a checkerboard flashing for the frames a texture takes to load is noise; it
  only says something once the texture failed.
