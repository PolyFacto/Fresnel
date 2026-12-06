# Assets procedure

This document describes how the engine loads assets, through the `fresnel_assets` crate (see [`overview.md`](../design/overview.md)). It covers starting the asset manager, loading assets and reading them through their handles, writing the handles to scenes and saves, the hot reload of assets, the images, the depth maps and the maps of the materials, adding a new kind of asset, how to see the loads in Tracy, and how to test the crate.

## 1. Start the asset manager

The engine starts one `Assets`, at its start, with the job system and the root folder of the assets:

```rust
let jobs = Arc::new(fresnel_jobs::JobSystem::new(fresnel_jobs::JobConfig::default())?);
let mut assets = fresnel_assets::Assets::new(Arc::clone(&jobs), AssetConfig::new("assets"))?;
```

`Assets` starts a thread of its own, named `assets`, which reads the files: reading a file blocks, and a job must not block (see [`jobs.md`](jobs.md)). It reads every file asked for since its last batch, then decodes them in parallel, one job per file, on the job system. It keeps the job system in an `Arc`, since its thread outlives any borrow.

Dropping the `Assets` cancels the loads that have not started yet, waits for the others, and stops its thread.

`Assets` is a resource of the ECS (see [`ecs.md`](ecs.md)). The game loop of `fresnel_engine` keeps it in the world once the setup of the game is done: the systems read assets with `Res<Assets>`, and load more with `ResMut<Assets>` (see [`engine.md`](engine.md)). Snapshots leave it out.

## 2. Load assets

`assets.load::<T>(path)` returns a `Handle<T>` right away, and the file is loaded in the background. The path is relative to the root folder, with `/` between the folders. It is not checked: an absolute path, or one that goes up with `..`, reaches out of the root folder.

```rust
let hero = assets.load::<Image>("sprites/hero.png");
```

- Loading the same path as the same type again gives the same handle, without reading the file again.
- A handle is an index: it can be copied, compared, hashed and stored in components. It is only meaningful for the `Assets` that made it.
- An asset stays loaded as long as the `Assets` exists.

### Handles in scenes and saves

A component or a resource that holds a handle can be written to the formats of the ECS, the scenes and the saves (see [`ecs.md`](ecs.md)): a handle is written as the path of its asset, and read back as the handle of that path. Since a handle is only meaningful for the `Assets` that made it, the formats write and read it within a call of that `Assets`:

| Method                  | Use                                                                                       |
|-------------------------|-------------------------------------------------------------------------------------------|
| `assets.writing(write)` | Runs `write`, in which each handle is written as the path of its asset, as given to `load` |
| `assets.reading(read)`  | Runs `read`, in which each path read gives the handle of that path, loaded as `load` does  |

```rust
let text = assets.writing(|| world.to_text())?;
let entities = assets.reading(|| copy.read_text(&text, &types))?;
```

```ron
"sprite": (image: "images/hero.png"),
```

- Outside of these calls, writing or reading a handle fails, and so does the whole write or read. A handle is an index, which does not say which `Assets` made it: one made by another `Assets` fails to write if no asset has its index, and otherwise writes the path of the asset at its index.
- The paths read are loaded even if the read fails afterwards. The same path as the same type gives the same handle as `load`.
- Only one `Assets` writes or reads its handles at a time on a thread: calling `writing` or `reading` inside another such call panics.
- The scenes read and save their files this way (see [`scene.md`](scene.md)): the components of the engine that hold handles, such as the sprites and the animators, are written in scenes by the paths of their assets.

## 3. Update once per frame

`assets.update()` stores the assets loaded since its last call, so that reading an asset takes no lock. The game loop calls it once per frame: until then, the assets loaded meanwhile stay `Loading`.

## 4. Read the assets

| Method                 | Use                                                              |
|------------------------|------------------------------------------------------------------|
| `assets.state(handle)` | `LoadState::Loading`, `LoadState::Loaded` or `LoadState::Failed` |
| `assets.get(handle)`   | The asset, once it is loaded                                     |
| `assets.error(handle)` | Why the asset failed to load, if it did                          |
| `assets.path(handle)`  | The path the asset was loaded from, as given to `load`           |

A load fails when no loader of the type is registered for the extension of the file (at once, in `load`), when the file cannot be read, when its loader rejects its bytes, or when its loader panics. Each failure is logged as an error (see [`log.md`](log.md)).

## 5. Hot reload

During development, when the file of an asset changes, the asset is loaded again, and its handles give the new version, without restarting the game.

### Turn it on

| Switch                    | Effect                                                                                                                        |
|---------------------------|-------------------------------------------------------------------------------------------------------------------------------|
| `hot_reload` feature      | Builds the watcher of the files, through the `notify` crate. Off by default, and in shipped builds                            |
| `AssetConfig::hot_reload` | Turns the hot reload off at run time when `false`. `AssetConfig::new` sets it to `true`; without the feature, it does nothing |

`assets.hot_reload()` says whether the hot reload is on. When the root folder cannot be watched, for example because it does not exist, `Assets::new` logs the error and the hot reload stays off.

### How it works

- The operating system reports the changes of the files of the root folder and its subfolders. A file must stay unchanged for 300 ms before it is loaded again, so that a file that an editor writes in several steps is read once it is whole.
- `assets.update()` sends the assets of the changed files to the loader thread, which reads and decodes them the same way as the first time, with the loader that read them first. A file loaded as several types reloads each of them.
- The reloaded asset is stored by a later `update`, and its state stays `Loaded` meanwhile: the game keeps the previous version until then.
- A file that fails to load again, because it was removed, cannot be read or is not a valid asset, keeps the previous version, and the error is logged.
- An asset that failed to load is tried again when its file changes: a file added or fixed then loads. An asset without a loader for its extension is not.
- When the operating system drops changes, for example after many files changed at once, every asset is loaded again, and a warning is logged.
- The paths are matched as written in `load`: a path that goes up with `..` or is absolute is never reloaded, and on a file system that ignores case, a path is written with the case of its file.

### Know that an asset changed

`assets.reloaded::<T>()` gives the handles of the assets of type `T` that the last `update` stored loaded again, each once, including those that had failed and now load. A crate that keeps a copy of an asset reads it once per frame, after `update`, and updates its copy:

```rust
assets.update();
for image in assets.reloaded::<Image>() {
    textures.upload(image, assets.get(image).unwrap());
}
```

A reload not read before the next `update` is no longer listed. Without the hot reload, the list is always empty, so the code that reads it needs no `cfg`.

## 6. Images, depth maps and materials

An `Image` is read from a PNG file by the `ImageLoader`, which `Assets::new` registers for the `png` extension. Its `pixels` are 8-bit red, green, blue and alpha, in rows from the top, with `width` and `height`.

Every PNG colour type and bit depth is read: palettes, grey and transparency are expanded to red, green, blue and alpha, and 16-bit samples are reduced to 8 bits. The colours stay as the file gives them, in sRGB, and the alpha is not premultiplied. An animated PNG gives its default image, the one shown by viewers that do not animate.

A `DepthMap`, the depth map of a sprite (see [`render.md`](render.md)), is read from a PNG file by the `DepthMapLoader`, which `Assets::new` registers for the `png` extension too: the type asked for chooses the loader. Its `samples` are 16-bit, one per pixel, in rows from the top, with `width` and `height`. Only 16-bit grey PNG files, without alpha, are read, at their full precision: any other colour type or bit depth fails, rather than give a depth map of 8 bits or less.

The normal maps and the ORM maps of the sprites are `Image`s too (see [`render.md`](render.md)): their values are linear, not sRGB, but they are read the same way, and the renderer reads their pixels as they are.

The other kinds of assets are added by the crates that use them, with the traits of section 7: the animations (see [`anim.md`](anim.md)) and the sounds (see [`audio.md`](audio.md)), whose loaders the engine registers.

## 7. Add a kind of asset

A crate adds a kind of asset with two traits: `Asset`, a marker implemented by hand on the type of the asset, and `AssetLoader`, which reads the asset from the bytes of a file. It then registers its loader:

```rust
struct Dialogue {
    lines: Vec<String>,
}
impl Asset for Dialogue {}

struct DialogueLoader;

impl AssetLoader for DialogueLoader {
    type Asset = Dialogue;
    type Error = std::str::Utf8Error;

    fn extensions(&self) -> &[&str] {
        &["dialogue"]
    }

    fn load(&self, bytes: &[u8]) -> Result<Dialogue, Self::Error> {
        let text = std::str::from_utf8(bytes)?;
        Ok(Dialogue { lines: text.lines().map(String::from).collect() })
    }
}

assets.register_loader(DialogueLoader);
```

- The extensions are given without the dot, and matched without regard to case.
- A loader runs as a job: it does not block on a lock or on I/O. The bytes of the file are read before it is called.
- Registering a loader for a type and an extension that already have one replaces it. A loader applies to the paths asked for afterwards only: the assets already asked for keep their state, even those that failed for want of a loader.

## 8. See the loads in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), the loader thread shows up as `assets`, each file read as an `asset read` zone, each decode as an `asset decode` zone inside a `job`, and each call to `update` as an `assets update` zone. The reloads show up the same way as the first loads.

## 9. Test the crate

```
cargo test -p fresnel_assets
cargo test -p fresnel_assets --features hot_reload
```

The tests write their PNG files into a temporary folder, encoded with the `png` crate, so the repository holds no image. They cover the loads in the background, the handles, the states and the failures, a kind of asset added by a test, the handles written to and read from both formats of the ECS, and every PNG colour type and bit depth, and the depth maps: their 16-bit samples kept, the other PNG files refused, and one file loaded both as an image and as a depth map. With the `hot_reload` feature, the tests of the hot reload write the files again, as editors save them, and wait for the watcher to report the changes: each of them takes up to a second.
