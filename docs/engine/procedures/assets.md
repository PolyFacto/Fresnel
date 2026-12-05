# Assets procedure

This document describes how the engine loads assets, through the `fresnel_assets` crate (see [`overview.md`](../design/overview.md)). It covers starting the asset manager, loading assets and reading them through their handles, the images, adding a new kind of asset, how to see the loads in Tracy, and how to test the crate.

## 1. Start the asset manager

The engine starts one `Assets`, at its start, with the job system and the root folder of the assets:

```rust
let jobs = Arc::new(fresnel_jobs::JobSystem::new(fresnel_jobs::JobConfig::default())?);
let mut assets = fresnel_assets::Assets::new(Arc::clone(&jobs), AssetConfig::new("assets"))?;
```

`Assets` starts a thread of its own, named `assets`, which reads the files: reading a file blocks, and a job must not block (see [`jobs.md`](jobs.md)). It reads every file asked for since its last batch, then decodes them in parallel, one job per file, on the job system. It keeps the job system in an `Arc`, since its thread outlives any borrow.

Dropping the `Assets` cancels the loads that have not started yet, waits for the others, and stops its thread.

## 2. Load assets

`assets.load::<T>(path)` returns a `Handle<T>` right away, and the file is loaded in the background. The path is relative to the root folder, with `/` between the folders. It is not checked: an absolute path, or one that goes up with `..`, reaches out of the root folder.

```rust
let hero = assets.load::<Image>("sprites/hero.png");
```

- Loading the same path as the same type again gives the same handle, without reading the file again.
- A handle is an index: it can be copied, compared, hashed and stored in components. It is only meaningful for the `Assets` that made it.
- An asset stays loaded as long as the `Assets` exists.

## 3. Update once per frame

`assets.update()` stores the assets loaded since its last call, so that reading an asset takes no lock. The game loop calls it once per frame: until then, the assets loaded meanwhile stay `Loading`.

## 4. Read the assets

| Method                 | Use                                                              |
|------------------------|------------------------------------------------------------------|
| `assets.state(handle)` | `LoadState::Loading`, `LoadState::Loaded` or `LoadState::Failed` |
| `assets.get(handle)`   | The asset, once it is loaded                                     |
| `assets.error(handle)` | Why the asset failed to load, if it did                          |

A load fails when no loader of the type is registered for the extension of the file (at once, in `load`), when the file cannot be read, when its loader rejects its bytes, or when its loader panics. Each failure is logged as an error (see [`log.md`](log.md)).

## 5. Images

An `Image` is read from a PNG file by the `ImageLoader`, which `Assets::new` registers for the `png` extension. Its `pixels` are 8-bit red, green, blue and alpha, in rows from the top, with `width` and `height`.

Every PNG colour type and bit depth is read: palettes, grey and transparency are expanded to red, green, blue and alpha, and 16-bit samples are reduced to 8 bits. The colours stay as the file gives them, in sRGB, and the alpha is not premultiplied. An animated PNG gives its default image, the one shown by viewers that do not animate.

## 6. Add a kind of asset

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

## 7. See the loads in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), the loader thread shows up as `assets`, each file read as an `asset read` zone, each decode as an `asset decode` zone inside a `job`, and each call to `update` as an `assets update` zone.

## 8. Test the crate

```
cargo test -p fresnel_assets
```

The tests write their PNG files into a temporary folder, encoded with the `png` crate, so the repository holds no image. They cover the loads in the background, the handles, the states and the failures, a kind of asset added by a test, and every PNG colour type and bit depth.
