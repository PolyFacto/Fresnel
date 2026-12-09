# 0032 — Image decoding through `png`, file watching through `notify` in development builds, texture compression through `intel_tex_2` in the packing tool

- **Status**: Accepted
- **Date**: 2026-12-09

## Context
M3 needs three dependencies before any asset code is written ([issue #53](https://github.com/PolyFacto/Fresnel/issues/53)),
each one required by [ADR 0003](0003-dependency-policy.md) to be approved first:

- **Image decoding.** The asset loader reads images from disk ([issue #55](https://github.com/PolyFacto/Fresnel/issues/55)),
  and the packing tool reads the frames the Blender render script exports ([issue #59](https://github.com/PolyFacto/Fresnel/issues/59)).
  Blender exports every layer of a sprite as PNG ([asset-pipeline.md](../asset-pipeline.md)); depth and normals need
  16 bits per channel, since 8 bits give visible steps in lighting and depth sorting.
- **File watching.** Hot reload ([issue #56](https://github.com/PolyFacto/Fresnel/issues/56)) must notice that a
  file changed, in development builds only: shipped games never reload.
- **GPU texture compression.** 8 directions × animations × layers is a lot of images ([ADR 0004](0004-pre-rendered-2-5d-sprites.md)).
  The packing tool compresses each layer into a block format the GPU reads as it is ([issue #62](https://github.com/PolyFacto/Fresnel/issues/62)):
  BC7 for color, BC5 for normals, BC4 for single-channel layers. Every target GPU reads these formats
  ([ADR 0011](0011-hardware-targets.md): GTX 1050 Ti, Steam Deck). The encoder runs when assets are packed, never in a game.

## Decision
- **`png` decodes images**, in the engine and in the tools. It is pure Rust, decodes 8 and 16 bits per channel, and
  is the PNG decoder the `image` crate itself uses. No other image format is read: Blender exports PNG, and EXR is not
  needed since 16-bit PNG carries the precision depth and normals need.
- **`notify` watches files, in development builds only**, behind the `dev` feature like `gilrs`
  ([ADR 0028](0028-gamepads.md)). It uses each system's own notifications (ReadDirectoryChangesW on Windows,
  inotify on Linux), so a change is seen as it happens. Its companion debouncer crates are not used: hot reload
  gathers the events of a burst itself (an export writing many files reloads once), which takes little code and
  stays under the engine's control.
- **`intel_tex_2` compresses textures, in the packing tool only** (`fresnel_tools`, [issue #59](https://github.com/PolyFacto/Fresnel/issues/59)).
  It binds Intel's ISPC Texture Compressor: fast, and among the best BC7 encoders in quality. It ships prebuilt
  kernels for Windows x64 and Linux x64, so building it needs no extra tool. Games depend on it in no build.
- **Compressed textures are stored in the engine's own asset format** (ADR 0003: asset formats are built in-house):
  no DDS or KTX2 crate.

## Consequences
- Three crates join the allowlist of ADR 0003. Each enters `Cargo.toml` with the task that first uses it (#55,
  #56, #62), never before.
- Release builds contain no file watching code. Hot reload cannot be offered to players without revisiting this ADR
  (modding, [ADR 0013](0013-modding-support.md), does not need it).
- `intel_tex_2`'s BC4 and BC5 encoders take 8-bit input: a compressed layer keeps about 8 bits of precision, whatever
  the source. That is invisible for color, roughness, metallic and AO, and likely for normals; for **depth** it may
  show as sorting artifacts where sprites overlap. #62 chooses each layer's format by measurement; depth may stay
  uncompressed (16 bits, four times the memory of BC4).
- Block formats work on 4 × 4 texel blocks: the atlas packer gives atlases sizes that are multiples of 4.
- Loading compressed textures needs the GPU's `TEXTURE_COMPRESSION_BC` feature, which every target GPU offers;
  #62 requests it when the device is opened.
- On Linux, `notify` watches each directory with one inotify watch. The system's limit (usually tens of thousands)
  is far above an asset tree's directories; if a project ever reaches it, the watcher reports an error and the game
  runs on without hot reload.

## Rejected alternatives
- **The `image` crate**: decodes some fifteen formats (JPEG, AVIF, GIF, TIFF…) the engine does not need, with
  their dependencies and their compile time; for PNG it calls `png` anyway.
- **EXR (the `exr` crate)**: floating-point layers are not needed, 16-bit PNG is precise enough, and EXR files are
  larger and slower to read.
- **Polling modification times in-house**: no dependency, but changes are seen only at the next poll, and each poll
  reads the metadata of every watched file, a cost that grows with the asset tree.
- **`texpresso`** (pure Rust): no BC7, the format color needs.
- **Basis Universal** (supercompressed textures transcoded at load time): smaller on disk, but lower quality than
  BC7 encoded directly, and a C++ dependency in the game itself.
- **Compressonator or `bc7enc_rdo` as external tools**: one more program to install and drive outside Cargo, for no
  gain in quality over the ISPC encoder.
