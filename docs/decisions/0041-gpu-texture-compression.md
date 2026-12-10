# 0041 — GPU texture compression: BC7 colors, BC4 depth, octahedral RG8 normals, in `.ftex` files, no mipmaps

- **Status**: Accepted; "no mipmaps", the fill of empty pixels and the `.ftex` version are superseded by
  [0048](0048-sprite-mipmaps.md): three levels, filled from the nearest covered pixel, version 2
- **Date**: 2026-12-09

## Context
8 directions × animations × layers is a lot of images ([ADR 0004](0004-pre-rendered-2-5d-sprites.md)). Packing keeps
about a tenth of the rendered pixels ([ADR 0038](0038-atlas-packing.md)), but every page is still uncompressed:
on the GPU, 22 bytes per pixel for the five layers (albedo, ORM and emission RGBA8, normals RGBA16, there being no
RGB16, depth R16). [ADR 0032](0032-image-decoding-file-watching-texture-compression.md) chose the encoder
(`intel_tex_2`, in the packing tool only) and an in-house file format, and left each layer's format to measurement
([issue #62](https://github.com/PolyFacto/Fresnel/issues/62)). The engine loads only the albedo until the G-buffer
(M4, [ADR 0039](0039-animated-sprites.md)).

Measured on the test model (one page of 2652 × 536 pixels, release build), over the pixels the model covers:

| Layer | Candidate | Bytes per pixel | What it lost |
|---|---|---|---|
| albedo | BC7 sRGB | 1 | PSNR 47.0 dB; 4 pixels of 1.4 million changed coverage |
| normals | BC5, octahedral | 1 | median 1.7°, 10% of pixels above 5°, 1% above 9.4°, max 18.8° |
| normals | RG8, octahedral, uncompressed | 2 | mean 0.33°, max 0.94° |
| depth | BC4 | 0.5 | mean 0.46 cm, 99% under 1.9 cm, max 5.0 cm (8 bits alone: mean 0.36 cm) |
| ORM | BC7 | 1 | PSNR 46.0 dB |
| emission | BC7 sRGB | 1 | PSNR 74.4 dB |

Before filling empty pixels (below), BC4 depth lost up to 19.7 cm and BC5 normals 19.7°: blocks at the model's
edges spent their few values on the empty pixels beside it. BC7's `slow` effort gains at most 0.6 dB over `basic`,
in three times the time (15.3 s against 5.0 s to pack the test model).

## Decision
- **Each layer's format**, chosen by the measurements above, in one place of the packer (`LayerEncoding::of`):

  | Layer | Format | Bytes per pixel |
  |---|---|---|
  | albedo | BC7 sRGB | 1 |
  | normal | RG8, octahedral mapping | 2 |
  | depth | BC4 | 0.5 |
  | orm | BC7 (linear) | 1 |
  | emission | BC7 sRGB | 1 |

  5.5 bytes per pixel for the five layers, against 22 uncompressed: **4 times less GPU memory**.
- **Normals are not block-compressed**: BC5 turns one pixel in ten by more than 5°, and sprite normals are the
  whole shape the light reveals, not a detail map over a mesh. They are stored in two bytes through the
  **octahedral mapping**, which holds every direction: X and Y with Z recomputed as positive would fail, since
  normals are in the world's space and a surface the camera sees from above may face slightly downward. The
  lighting shader (M4) unfolds them.
- **Empty pixels are filled before encoding**: outside the albedo, a pixel the model does not cover holds no
  meaning, so it takes the mean of the covered pixels of its 4 × 4 block. Albedo pixels stay as rendered.
- **BC7 at the encoder's `basic` effort.**
- **`.ftex` files** (`GpuImage`, `fresnel_assets`): a 16-byte header (`FTEX`, version 1, pixel format, width,
  height, little endian), then the blocks (or the pixels, for RG8), as the GPU reads them. The packer writes
  `<layer>_<page>.ftex` in place of the PNG pages; the tool writes them and the engine reads them through one
  definition. A version the build does not read is refused, asking for a new pack.
- **Textures load either PNG or `.ftex`**, told apart by the first bytes. A `.ftex` goes to the GPU as it is: no
  decoding on the CPU.
- **The device requires `TEXTURE_COMPRESSION_BC`**: every GPU of the hardware targets has it
  ([ADR 0011](0011-hardware-targets.md)); without it, the renderer stops at startup with `Error::MissingFeature`.
- **Every pack measures what compression lost** and logs it per layer, through an in-house decoder of BC4 and BC7
  (the encoder decodes nothing): PSNR for colors, coverage changes for albedo, degrees for normals, centimeters for
  depth. The decoder also tests that encoder and decoder agree.
- **No mipmaps.** Bilinear filtering stays clean while a screen pixel covers at most about 2 texels. At the default
  zoom (a 16:9 area 20 m high) and 64 pixels per meter, a screen pixel covers 1.19 texels at 1080p, 0.59 in 4K,
  and 1.78 on the Steam Deck (1280 × 800, whose width sets the scale). The 1-pixel margin of ADR 0038 stays.

## Consequences
- The test model takes 7.5 MiB of GPU memory with every layer, where uncompressed layers would take 29.8 MiB. The
  engine loads its albedo in 1.36 MiB, where it took 5.42 MiB, and reads it in 1.7 ms instead of 7.5 ms.
- No visible loss in the demo: the albedo keeps a PSNR of 47 dB, above what an eye tells apart (about 40); the
  other layers wait for M4 to be seen, and their losses are measured at every pack.
- Packing the test model takes 5 s instead of 1.4 s.
- **On disk**, `.ftex` pages are larger than PNG ones (7.8 MB against 2.1 MB for the test model), since atlases are
  mostly empty and PNG compresses empty space. Steam compresses depots: the download shrinks to about 0.5 MB
  (LZMA). If the installed size matters, a compressed content archive at shipping time is the lever (0.8 MB with
  deflate); [open-questions.md](../open-questions.md).
- **Depth precision scales with the sprite's depth range**: 1.9 cm for 99% of the pixels over the test model's
  3.65 m. A building ten times deeper would lose ten times more. Per-asset pack settings
  ([issue #73](https://github.com/PolyFacto/Fresnel/issues/73)) will let such a sprite keep 16-bit depth, or any
  layer that compresses badly.
- The Steam Deck at the default zoom is near the limit (1.78): a game zooming out further, or a sprite drawn
  smaller than its render, needs mipmaps. Margins between frames then grow to `2^levels` pixels, and each level is
  encoded; per-asset pack settings (#73) can give them to the sprites that need them.
- Packed sprites made before this change must be packed again (their PNG pages are no longer read).
- The BC5 format is not used: `intel_tex_2`'s BC5 encoder stays in the crate, unused.

## Rejected alternatives
- **BC5 normals**: half the memory of RG8, but one pixel in ten turned by more than 5°, which shows as blocky
  shading on smooth surfaces.
- **16-bit depth (R16)**: four times BC4's memory for a precision the test model does not need; kept for per-asset
  settings (#73).
- **BC1 for colors**: half of BC7's memory, but lower quality on smooth gradients, and a cut-out alpha only.
- **DDS or KTX2 files**: formats with many options the engine does not use, and a crate each (ADR 0032).
- **Mipmaps now**: wider margins, more memory (a third more), for a zoom no game asks for yet.
- **Measuring on the GPU** (rendering the compressed pages and reading them back): exact, but the tool would need
  a GPU; the decoder is a few hundred lines and tests the encoding.
