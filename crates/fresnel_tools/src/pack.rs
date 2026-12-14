//! The `pack` command: a rendered sprite's frames packed into atlas pages, one image per layer and page, and a
//! description of where each frame lies (docs/asset-pipeline.md, ADR 0038).
//!
//! Frames rendered larger than packed are first reduced to their packed size (ADR 0049). Each frame is trimmed to
//! the pixels its model covers, read from the albedo's alpha; every layer of the frame is cut the same way and
//! placed at the same spot of its page. Layers are packed one after the other, so that a
//! sprite of thousands of frames never holds more than one layer's pages in memory. Each page is given its mipmaps
//! (ADR 0048) and compressed for the GPU (ADR 0041), and what compression lost is measured and logged. The model's
//! pack settings (ADR 0072) say how many mipmaps, which layers stay uncompressed, and the tile it covers if it is
//! laid edge to edge with others: what it shows beyond is packed farther from the camera (ADR 0085). The model's
//! collision (ADR 0057) and shadow mesh (ADR 0061), if it has them, are checked and carried next to the
//! description, which says whether it has a shadow mesh, and names the model.

mod description;
mod layout;
mod output;
mod tile;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use fresnel_assets::{PackSettings, PackedSprite, SpriteLayer};

use crate::cli::PackRequest;
use crate::collision::{self, COLLISION_FILE};
use crate::compress::{self, LayerEncoding, Loss};
use crate::error::{Error, RenderChange};
use crate::game::Game;
use crate::image::{Image, LayerFormat, Rect};
use crate::mipmap::{self, Coverage};
use crate::shadow;
use crate::sprite::{DESCRIPTION_FILE, FrameId, RenderedSprite};
use layout::Layout;
use output::Output;
use tile::Tile;

/// Largest side of an atlas page, in pixels: every target GPU reads textures this large (ADR 0011), and one page
/// of one layer stays within 128 MiB before compression, 16 MiB after.
const MAX_PAGE_PX: u32 = 4096;
/// Centimeters of a meter, for the log.
const CM_PER_M: f32 = 100.0;

/// A frame of the rendered sprite, and where its model lies.
#[derive(Debug)]
struct Frame<'a> {
    id: FrameId<'a>,
    /// The rendered pixels holding the model, whole packed pixels, and the coverage of each, row after row (the
    /// albedo's alpha): `None` if the model covers none.
    rendered: Option<(Rect, Vec<u8>)>,
    /// The packed pixels the model covers, in the packed frame: `None` if it covers none.
    bounds: Option<Rect>,
}

impl<'a> Frame<'a> {
    /// The frame `id` of `sprite`, whose albedo as rendered is `albedo`.
    fn of(id: FrameId<'a>, sprite: &RenderedSprite, albedo: &Image) -> Self {
        let Some(covered) = albedo.coverage_bounds() else {
            return Self {
                id,
                rendered: None,
                bounds: None,
            };
        };
        let region = whole_packed_pixels(covered, sprite.supersampling);
        let albedo = albedo.crop(region);
        let alpha = albedo.alpha();
        let bounds = mipmap::reduce(
            &albedo,
            SpriteLayer::Albedo,
            &coverage(region, &alpha, sprite),
            sprite.alpha(),
        )
        .coverage_bounds()
        .map(|bounds| Rect {
            x: region.x / sprite.supersampling + bounds.x,
            y: region.y / sprite.supersampling + bounds.y,
            ..bounds
        });
        Self {
            id,
            rendered: bounds.map(|_| (region, alpha)),
            bounds,
        }
    }

    /// Its `layer` packed: the frame of `sprite` rendered into `directory`, cut to the model and reduced to its
    /// packed size, and the pixels the model covers in it. `None` if the model covers none. What the depth layers
    /// show beyond `tile`, the model's if it has one, is moved back.
    fn packed(
        &self,
        directory: &Path,
        (sprite, tile): (&RenderedSprite, Option<&Tile>),
        layer: SpriteLayer,
    ) -> Result<Option<(Image, Rect)>, Error> {
        let (Some((region, alpha)), Some(bounds)) = (&self.rendered, self.bounds) else {
            return Ok(None);
        };
        let mut rendered = read_frame(directory, sprite, self.id, layer)?.crop(*region);
        if let Some(tile) = tile
            && matches!(layer, SpriteLayer::Depth | SpriteLayer::BackDepth)
        {
            let mut values = rendered.values();
            // The depth layer places a pixel on the model, for the back depth as well.
            let depth = match layer {
                SpriteLayer::Depth => values.clone(),
                _ => read_frame(directory, sprite, self.id, SpriteLayer::Depth)?
                    .crop(*region)
                    .values(),
            };
            tile.push_back(self.id.direction, *region, &depth, &mut values);
            rendered = Image::from_values(rendered.format(), region.width, region.height, &values);
        }
        let coverage = coverage(*region, alpha, sprite);
        let within = Rect {
            x: bounds.x - region.x / sprite.supersampling,
            y: bounds.y - region.y / sprite.supersampling,
            ..bounds
        };
        Ok(Some((
            mipmap::reduce(&rendered, layer, &coverage, sprite.alpha()),
            within,
        )))
    }
}

/// The coverage of a `region` of a frame of `sprite`, whose albedo's alpha there is `alpha`: as rendered, then
/// halved down to the packed size.
fn coverage(region: Rect, alpha: &[u8], sprite: &RenderedSprite) -> Coverage {
    Coverage::of_alpha(region.width, region.height, alpha, sprite.halvings() + 1)
}

/// `rect` grown to whole packed pixels: its corners on multiples of `supersampling`.
fn whole_packed_pixels(rect: Rect, supersampling: u32) -> Rect {
    let (left, top) = (
        rect.x / supersampling * supersampling,
        rect.y / supersampling * supersampling,
    );
    let (right, bottom) = (
        (rect.x + rect.width).next_multiple_of(supersampling),
        (rect.y + rect.height).next_multiple_of(supersampling),
    );
    Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// Packs the sprite rendered into `request.input` into `request.output`.
///
/// # Errors
///
/// Any [`Error`] about the project settings or the model's pack settings, about the rendered sprite (its
/// description, directions other than its settings ask for, a missing or invalid frame, a frame larger than a
/// page, an invalid collision or shadow mesh), or about the output directory.
pub(crate) fn run(request: &PackRequest) -> Result<(), Error> {
    let started = Instant::now();
    let game = Game::load(&request.project)?;
    let rendered = RenderedSprite::load(&request.input)?;
    let settings = pack_settings(&game, &rendered, &request.input)?;
    rendered.check_frames(&request.input)?;
    let levels = settings.levels();
    let carried = [
        (COLLISION_FILE, collision::rendered(&request.input)?),
        (
            PackedSprite::SHADOW_MESH_FILE,
            shadow::rendered(&request.input)?,
        ),
    ];
    let has_shadow_mesh = carried[1].1.is_some();
    prepare_output(&request.input, &request.output)?;

    let (frames, layout) = lay_out(&request.input, &rendered, levels)?;
    let tile = tile_of(&settings, &game, &rendered);

    let mut output = Output::new(&request.output);
    let mut coverage = Vec::new();
    for layer in SpriteLayer::ALL {
        let pages = compose(
            &request.input,
            (&rendered, tile.as_ref()),
            &frames,
            &layout,
            layer,
        )?;
        if layer == SpriteLayer::Albedo {
            coverage = pages
                .iter()
                .map(|albedo| Coverage::of(albedo, levels))
                .collect();
        }
        let encoding = LayerEncoding::of(layer, &settings);
        let mut report = LayerReport::default();
        for ((page, image), coverage) in (0..).zip(&pages).zip(&coverage) {
            let levels = mipmap::levels(image, layer, coverage);
            let compressed = compress::compress(&levels, encoding);
            for (index, level) in (0..).zip(&levels) {
                let loss = if index == 0 {
                    &mut report.full_size
                } else {
                    &mut report.mipmaps
                };
                loss.measure(layer, (index, level), &compressed, coverage);
            }
            report.rendered_bytes += image.byte_count();
            report.compressed_bytes += compressed.data().len();
            output.write(&layer.page_file(page), &compressed.encode())?;
        }
        fresnel_core::info!(
            "{}",
            report.describe(layer, encoding, rendered.depth_range_m)
        );
    }
    let page_count = u32::try_from(layout.page_sizes_px.len()).expect("fewer pages than frames");
    let mut removed = output.remove_former_pages(page_count)?;
    for (name, bytes) in carried {
        match bytes {
            Some(bytes) => output.write(name, &bytes)?,
            None => removed += usize::from(output.remove(name)?),
        }
    }
    let packed = description::describe(
        &rendered,
        (&frames, &layout),
        has_shadow_mesh,
        settings.decals,
    );
    output.write(DESCRIPTION_FILE, description::to_text(&packed).as_bytes())?;

    let (width, height) = rendered.packed_size_px();
    let rendered_pixels = frames.len() as u64 * u64::from(width) * u64::from(height);
    let packed_pixels: u64 = layout
        .page_sizes_px
        .iter()
        .map(|&(width, height)| u64::from(width) * u64::from(height))
        .sum();
    fresnel_core::info!(
        "packed `{}` into `{}`: {} frames from {} directions on {page_count} page(s) of {:?} px with {} \
         mipmap level(s), {packed_pixels} pixels per layer where the frames had {rendered_pixels} ({:.0}%); {} \
         files written, {} unchanged, {removed} former removed, in {:.1} s",
        request.input.display(),
        request.output.display(),
        frames.len(),
        rendered.directions,
        layout.page_sizes_px,
        settings.mipmaps,
        percent(packed_pixels, rendered_pixels),
        output.written,
        output.unchanged,
        started.elapsed().as_secs_f32()
    );
    Ok(())
}

/// The frames of `rendered`, the sprite rendered into `directory`, and where they lie in pages of `levels` levels.
///
/// # Errors
///
/// [`Error::ReadFrame`] or [`Error::InvalidFrame`] if an albedo frame cannot be read, [`Error::FrameTooLarge`] if
/// a frame does not fit in a page.
fn lay_out<'a>(
    directory: &Path,
    rendered: &'a RenderedSprite,
    levels: u32,
) -> Result<(Vec<Frame<'a>>, Layout), Error> {
    let frames = rendered
        .frames()
        .map(|id| {
            let albedo = read_frame(directory, rendered, id, SpriteLayer::Albedo)?;
            Ok(Frame::of(id, rendered, &albedo))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let sizes: Vec<_> = frames
        .iter()
        .map(|frame| {
            frame
                .bounds
                .map_or((0, 0), |bounds| (bounds.width, bounds.height))
        })
        .collect();
    let layout =
        layout::lay_out(&sizes, MAX_PAGE_PX, levels).map_err(|too_large| Error::FrameTooLarge {
            path: directory.join(frames[too_large.index].id.path(SpriteLayer::Albedo)),
            size_px: too_large.size_px,
            max_px: MAX_PAGE_PX,
        })?;
    Ok((frames, layout))
}

/// The pack settings of the model `rendered`, the sprite rendered into `directory`, was rendered from: the
/// defaults if its description does not name its model. Its directions must be those the settings ask for, and,
/// if static, its shadows cast as they say.
///
/// # Errors
///
/// [`Error::Settings`] if the settings are invalid, [`Error::RenderedOtherwise`] if the sprite was rendered from
/// other directions, or, static, casting its shadows otherwise.
fn pack_settings(
    game: &Game,
    rendered: &RenderedSprite,
    directory: &Path,
) -> Result<PackSettings, Error> {
    let file = rendered
        .model
        .as_deref()
        .map(|model| PackSettings::path_of(&game.model(model)));
    let settings = match &file {
        Some(file) => PackSettings::load(file)?,
        None => {
            fresnel_core::info!(
                "`{}` does not name its model: packed with the default pack settings",
                directory.display()
            );
            PackSettings::default()
        }
    };
    let expected = settings.directions_or(game.settings.sprite_directions);
    if rendered.directions != expected {
        let asking: PathBuf = match (settings.directions, file) {
            (Some(_), Some(file)) => file,
            _ => game.project_file().to_owned(),
        };
        return Err(Error::RenderedOtherwise {
            rendered: directory.to_owned(),
            change: RenderChange::Directions {
                found: rendered.directions,
                expected,
            },
            settings: asking,
        });
    }
    if rendered.decal != settings.decal {
        return Err(Error::RenderedOtherwise {
            rendered: directory.to_owned(),
            change: RenderChange::Decal {
                found: rendered.decal,
                expected: settings.decal,
            },
            settings: file.unwrap_or_else(|| game.project_file().to_owned()),
        });
    }
    // An animated model casts in screen space whatever its settings say: only a static one depends on them.
    if let Some(file) = file
        && rendered.is_static()
        && rendered.shadow != settings.shadow
    {
        return Err(Error::RenderedOtherwise {
            rendered: directory.to_owned(),
            change: RenderChange::Shadow {
                found: rendered.shadow,
                expected: settings.shadow,
            },
            settings: file,
        });
    }
    Ok(settings)
}

/// Creates the output directory, refusing the rendered sprite's own: its description would be overwritten.
fn prepare_output(input: &Path, output: &Path) -> Result<(), Error> {
    fs::create_dir_all(output).map_err(|source| Error::CreateOutput {
        path: output.to_owned(),
        source,
    })?;
    if let (Ok(input), Ok(output)) = (fs::canonicalize(input), fs::canonicalize(output))
        && input == output
    {
        return Err(Error::OutputIsInput { path: output });
    }
    Ok(())
}

/// Reads the `layer` of the frame `id` of the sprite rendered into `directory`, checking its format and size.
fn read_frame(
    directory: &Path,
    rendered: &RenderedSprite,
    id: FrameId<'_>,
    layer: SpriteLayer,
) -> Result<Image, Error> {
    let path = directory.join(id.path(layer));
    let bytes = fs::read(&path).map_err(|source| Error::ReadFrame {
        path: path.clone(),
        source,
    })?;
    let image =
        Image::decode(&bytes, LayerFormat::of(layer)).map_err(|problem| Error::InvalidFrame {
            path: path.clone(),
            problem,
        })?;
    if image.size() != rendered.size_px {
        let ((width, height), (expected_width, expected_height)) = (image.size(), rendered.size_px);
        return Err(Error::InvalidFrame {
            path,
            problem: format!(
                "it is {width}×{height} px, expected {expected_width}×{expected_height}"
            ),
        });
    }
    Ok(image)
}

/// The tile of the model of `rendered`, if its `settings` give it one: what it shows beyond is packed farther from
/// the camera. A decal's texture has none: it lies on what it lands on, and reaches under no neighbor.
fn tile_of(settings: &PackSettings, game: &Game, rendered: &RenderedSprite) -> Option<Tile> {
    let (width_m, depth_m) = settings.tile_m.filter(|_| !rendered.decal)?;
    fresnel_core::info!(
        "a tile of {width_m} × {depth_m} m: what the model shows beyond it is packed {} cm farther from the camera",
        tile::PUSH_M * CM_PER_M
    );
    Some(Tile::of((width_m, depth_m), &game.settings, rendered))
}

/// The pages of `layer`: each frame's covered pixels, packed, copied where `layout` places it, empty pixels
/// elsewhere. `rendered` is the sprite, and its model's tile if it has one.
fn compose(
    directory: &Path,
    rendered: (&RenderedSprite, Option<&Tile>),
    frames: &[Frame<'_>],
    layout: &Layout,
    layer: SpriteLayer,
) -> Result<Vec<Image>, Error> {
    let format = LayerFormat::of(layer);
    let mut pages: Vec<_> = layout
        .page_sizes_px
        .iter()
        .map(|&(width, height)| Image::empty(format, width, height))
        .collect();
    for (frame, placement) in frames.iter().zip(&layout.placements) {
        let Some(placement) = placement else {
            continue;
        };
        if let Some((image, bounds)) = frame.packed(directory, rendered, layer)? {
            pages[placement.page as usize].copy(&image, bounds, placement.x, placement.y);
        }
    }
    Ok(pages)
}

/// What packing did to one layer: its size as rendered and compressed, and what compression lost at the full size
/// and on the mipmaps.
#[derive(Debug, Default)]
struct LayerReport {
    /// Bytes of its pages' pixels as rendered (PNG's formats), and compressed with their mipmaps.
    rendered_bytes: usize,
    compressed_bytes: usize,
    full_size: Loss,
    mipmaps: Loss,
}

impl LayerReport {
    /// The log's line about `layer`, stored in `encoding`, whose depth layer spans `depth_range_m`.
    fn describe(
        &self,
        layer: SpriteLayer,
        encoding: LayerEncoding,
        depth_range_m: (f32, f32),
    ) -> String {
        /// Bytes of a mebibyte.
        const MIB: f64 = (1 << 20) as f64;
        let mut full_size = describe_loss(&self.full_size, layer, depth_range_m);
        // Coverage is 0 or 1 at the full size only: on the mipmaps, compression moves shares of a pixel.
        if layer == SpriteLayer::Albedo {
            full_size += &format!(
                ", {} pixel(s) changed coverage",
                self.full_size.coverage_changes
            );
        }
        format!(
            "{} in {}: {:.2} MiB where rendered pixels take {:.2} MiB ({:.0}%); lost on the covered pixels: \
             {full_size}; on their mipmaps: {}",
            layer.name(),
            encoding.format().name(),
            self.compressed_bytes as f64 / MIB,
            self.rendered_bytes as f64 / MIB,
            percent(self.compressed_bytes as u64, self.rendered_bytes as u64),
            if self.mipmaps.is_measured() {
                describe_loss(&self.mipmaps, layer, depth_range_m)
            } else {
                "none".to_owned()
            },
        )
    }
}

/// `loss`, of `layer` of a sprite whose depth layer spans `depth_range_m`, as the log gives it.
fn describe_loss(loss: &Loss, layer: SpriteLayer, depth_range_m: (f32, f32)) -> String {
    match layer {
        SpriteLayer::Albedo | SpriteLayer::Orm | SpriteLayer::Emission
            if loss.psnr_db().is_infinite() =>
        {
            "nothing".to_owned()
        }
        SpriteLayer::Albedo | SpriteLayer::Orm | SpriteLayer::Emission => {
            format!("PSNR {:.1} dB", loss.psnr_db())
        }
        SpriteLayer::Normal => {
            format!("mean {:.2}°, max {:.1}°", loss.mean(), loss.max())
        }
        SpriteLayer::Depth | SpriteLayer::BackDepth => {
            let span_cm = f64::from((depth_range_m.1 - depth_range_m.0) * CM_PER_M);
            format!(
                "mean {:.2} cm, max {:.1} cm",
                loss.mean() * span_cm,
                loss.max() * span_cm
            )
        }
    }
}

/// `part` as a percentage of `whole`, for the log.
fn percent(part: u64, whole: u64) -> f64 {
    const PERCENT: f64 = 100.0;
    if whole == 0 {
        0.0
    } else {
        PERCENT * part as f64 / whole as f64
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use fresnel_assets::{
        Asset, CollisionMesh, CollisionTriangle, GpuImage, PackedFrame, PackedSprite,
        ShadowCasting, ShadowMesh,
    };
    use fresnel_core::math::Vec3;

    use super::*;
    use crate::collision::CollisionError;
    use crate::test_support::TemporaryDirectory;

    /// A rendered sprite of 6 frames of 24 × 24 pixels: 2 directions of `idle` (2 frames) and `walk` (1 frame).
    const RENDERED: &str = r#"RenderedSprite(
    size_px: (24, 24),
    anchor_px: (12, 20),
    depth_range_m: (-1.0, 1.0),
    directions: 2,
    animations: [
        (name: "idle", frames: 2, frames_per_second: 8.0),
        (name: "walk", frames: 1, frames_per_second: 12.0),
    ],
)"#;
    /// Index of the frame of [`RENDERED`] that covers nothing.
    const EMPTY_FRAME: u32 = 3;

    /// What frame `index` of [`RENDERED`] covers: a rectangle growing and moving with the index.
    fn coverage(index: u32) -> Option<Rect> {
        (index != EMPTY_FRAME).then_some(Rect {
            x: 2 + index,
            y: 1 + index,
            width: 4 + index,
            height: 6 + index,
        })
    }

    /// Frame `index`'s pixel at `(x, y)` in `layer`: a byte telling the frame and layer apart where the frame
    /// covers the pixel. Only albedo is empty elsewhere: other layers hold values there, which no one reads.
    fn rendered_pixel(index: u32, layer: SpriteLayer, x: u32, y: u32) -> Vec<u8> {
        let value = 1 + 10 * index as u8 + layer as u8;
        let bytes = LayerFormat::of(layer).bytes_per_pixel();
        let is_covered = coverage(index).is_some_and(|rect| {
            (rect.x..rect.x + rect.width).contains(&x)
                && (rect.y..rect.y + rect.height).contains(&y)
        });
        match layer {
            SpriteLayer::Albedo if is_covered => vec![value, value, value, u8::MAX],
            SpriteLayer::Albedo => vec![0; bytes],
            _ => vec![value; bytes],
        }
    }

    /// The description of [`RENDERED`] rendered `supersampling` times larger.
    fn description(supersampling: u32) -> String {
        if supersampling == 1 {
            return RENDERED.to_owned();
        }
        RENDERED.replace(
            "size_px: (24, 24),\n    anchor_px: (12, 20),",
            &format!(
                "size_px: ({0}, {0}),\n    anchor_px: ({1}, {2}),\n    supersampling: {supersampling},",
                24 * supersampling,
                12 * supersampling,
                20 * supersampling
            ),
        )
    }

    /// The project settings file of the tests' game, at the root of the rendered directory: sprites of 2
    /// directions, as [`RENDERED`].
    const PROJECT_FILE: &str = "project.ron";
    /// The model of [`RENDERED`] when it names it, from the game's root, and its pack settings.
    const MODEL: &str = "art/sign.blend";
    const MODEL_SETTINGS: &str = "art/sign.pack.ron";

    /// Renders [`RENDERED`] into `directory`, `supersampling` times larger: each pixel a square of that side. The
    /// directory is also the root of the game, holding its project settings.
    fn render(directory: &TemporaryDirectory, supersampling: u32) {
        render_described(directory, &description(supersampling));
    }

    /// Renders [`RENDERED`] into `directory` from [`MODEL`], whose pack settings are `settings`.
    fn render_from_model(directory: &TemporaryDirectory, settings: &str) {
        let described = RENDERED.replace(
            "directions: 2,",
            &format!("directions: 2,\n    model: \"{MODEL}\","),
        );
        render_described(directory, &described);
        directory.write(Path::new(MODEL_SETTINGS), settings.as_bytes());
    }

    /// Renders the frames `description` promises into `directory`, with the game's project settings.
    fn render_described(directory: &TemporaryDirectory, description: &str) {
        directory.write(Path::new(PROJECT_FILE), b"(sprite_directions: 2)");
        directory.write(Path::new(DESCRIPTION_FILE), description.as_bytes());
        let sprite = RenderedSprite::load(directory.path()).expect("the description is valid");
        let (width, height) = sprite.size_px;
        let supersampling = sprite.supersampling;
        for (index, id) in (0..).zip(sprite.frames()) {
            for layer in SpriteLayer::ALL {
                let image = Image::from_fn(LayerFormat::of(layer), width, height, |x, y| {
                    rendered_pixel(index, layer, x / supersampling, y / supersampling)
                });
                directory.write(&id.path(layer), &image.encode());
            }
        }
    }

    fn pack(input: &TemporaryDirectory, output: &Path) -> Result<(), Error> {
        run(&PackRequest {
            input: input.path().to_owned(),
            project: input.path().join(PROJECT_FILE),
            output: output.to_owned(),
        })
    }

    /// The files of `directory`, by name, with their bytes.
    fn files(directory: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files: Vec<_> = fs::read_dir(directory)
            .expect("the directory can be listed")
            .map(|entry| {
                let path = entry.expect("the entry can be read").path();
                let bytes = fs::read(&path).expect("the file can be read");
                (
                    path.strip_prefix(directory)
                        .expect("in the directory")
                        .to_owned(),
                    bytes,
                )
            })
            .collect();
        files.sort();
        files
    }

    #[test]
    fn every_layer_of_every_frame_lies_where_the_description_says() {
        let rendered = TemporaryDirectory::new("pack_rendered");
        render(&rendered, 1);
        let packed = TemporaryDirectory::new("pack_packed");
        pack(&rendered, packed.path()).expect("the sprite packs");
        let sprite = check_packed(packed.path(), &PackSettings::default());
        assert_eq!(sprite.model, None);
    }

    #[test]
    fn a_sprite_packs_as_its_models_settings_say() {
        let rendered = TemporaryDirectory::new("pack_settings_rendered");
        render_from_model(&rendered, "(mipmaps: 0, uncompressed: [albedo, orm])");
        let packed = TemporaryDirectory::new("pack_settings_packed");
        pack(&rendered, packed.path()).expect("the sprite packs");
        let settings = PackSettings {
            mipmaps: 0,
            uncompressed: vec![SpriteLayer::Albedo, SpriteLayer::Orm],
            ..PackSettings::default()
        };
        let sprite = check_packed(packed.path(), &settings);
        assert_eq!(sprite.model.as_deref(), Some(MODEL));
    }

    #[test]
    fn what_a_model_shows_beyond_its_tile_is_packed_deeper_and_nothing_else_changes() {
        let pack_with = |name: &str, settings: &str| {
            let rendered = TemporaryDirectory::new(name);
            render_from_model(&rendered, settings);
            let packed = rendered.path().join("packed");
            pack(&rendered, &packed).expect("the sprite packs");
            files(&packed)
        };
        let plain = pack_with("pack_tile_plain", "()");
        // A tile smaller than any frame: every frame shows the model beyond it.
        let tiled = pack_with("pack_tile_tiled", "(tile_m: (0.05, 0.05))");
        assert_eq!(plain.len(), tiled.len());
        for ((name, plain), (_, tiled)) in plain.iter().zip(&tiled) {
            let is_depth = [SpriteLayer::Depth, SpriteLayer::BackDepth]
                .iter()
                .any(|layer| *name == layer.page_file(0));
            assert_eq!(plain != tiled, is_depth, "{}", name.display());
        }
    }

    #[test]
    fn a_sprite_rendered_from_other_directions_than_its_settings_say_is_refused() {
        let rendered = TemporaryDirectory::new("pack_settings_directions");
        render_from_model(&rendered, "(directions: 4)");
        let output = rendered.path().join("packed");
        match pack(&rendered, &output) {
            Err(Error::RenderedOtherwise {
                change:
                    RenderChange::Directions {
                        found: 2,
                        expected: 4,
                    },
                settings,
                ..
            }) => assert_eq!(settings, rendered.path().join(MODEL_SETTINGS)),
            other => panic!("4 directions are asked for, got {other:?}"),
        }

        rendered.write(Path::new(MODEL_SETTINGS), b"()");
        rendered.write(Path::new(PROJECT_FILE), b"(sprite_directions: 8)");
        match pack(&rendered, &output) {
            Err(Error::RenderedOtherwise {
                change: RenderChange::Directions { expected: 8, .. },
                settings,
                ..
            }) => assert_eq!(settings, rendered.path().join(PROJECT_FILE)),
            other => panic!("the project asks for 8 directions, got {other:?}"),
        }
    }

    #[test]
    fn a_static_sprite_rendered_casting_otherwise_than_its_settings_say_is_refused() {
        let rendered = TemporaryDirectory::new("pack_settings_shadow");
        render_from_model(&rendered, "(shadow: collision)");
        let described = fs::read_to_string(rendered.path().join(DESCRIPTION_FILE))
            .expect("the description exists");
        let still = described
            .replace(r#""idle", frames: 2"#, r#""static", frames: 3"#)
            .replace(
                "        (name: \"walk\", frames: 1, frames_per_second: 12.0),\n",
                "",
            );
        rendered.write(Path::new(DESCRIPTION_FILE), still.as_bytes());
        let error = pack(&rendered, &rendered.path().join("packed"));
        let message = error.as_ref().map_err(ToString::to_string).err();
        match error {
            Err(Error::RenderedOtherwise {
                change:
                    RenderChange::Shadow {
                        found: ShadowCasting::Object,
                        expected: ShadowCasting::Collision,
                    },
                settings,
                ..
            }) => assert_eq!(settings, rendered.path().join(MODEL_SETTINGS)),
            other => panic!("the collision is asked to cast, got {other:?}"),
        }
        let message = message.expect("refused");
        assert!(
            message.contains("casting its shadows by `object`")
                && message.contains("asks for `collision`"),
            "{message}"
        );
    }

    #[test]
    fn an_animated_sprite_packs_whatever_its_settings_say_of_shadows() {
        let rendered = TemporaryDirectory::new("pack_settings_animated_shadow");
        render_from_model(&rendered, "(shadow: collision)");
        let packed = TemporaryDirectory::new("pack_settings_animated_shadow_packed");
        pack(&rendered, packed.path()).expect("an animated model casts in screen space");
    }

    /// Checks the sprite packed into `packed` with `settings`, as the engine loads it: every layer of every frame
    /// where its description says, in its format, with its mipmaps. Returns its description.
    fn check_packed(packed: &Path, settings: &PackSettings) -> PackedSprite {
        let bytes = fs::read(packed.join(DESCRIPTION_FILE)).expect("the description exists");
        // As the engine loads it: read and checked.
        let sprite = PackedSprite::decode(&bytes).expect("the description is valid");
        assert_eq!((sprite.directions, sprite.depth_range_m), (2, (-1.0, 1.0)));
        let frames: Vec<PackedFrame> = sprite
            .animations
            .iter()
            .flat_map(|animation| animation.frames.iter().flatten())
            .copied()
            .collect();
        assert_eq!(frames.len(), 6);
        for layer in SpriteLayer::ALL {
            let pages: Vec<_> = (0..)
                .zip(&sprite.page_sizes_px)
                .map(|(page, &(width, _))| {
                    let bytes =
                        fs::read(packed.join(layer.page_file(page))).expect("the page exists");
                    let image = GpuImage::decode(&bytes).expect("the page is valid");
                    assert_eq!(image.format(), LayerEncoding::of(layer, settings).format());
                    assert_eq!(image.levels(), settings.levels());
                    (compress::decompress(&image, layer, 0), width)
                })
                .collect();
            let channels = LayerFormat::of(layer).channels();
            for (index, frame) in (0..).zip(&frames) {
                let Some(rect) = coverage(index) else {
                    assert_eq!(frame.size_px, (0, 0));
                    continue;
                };
                assert_eq!(frame.size_px, (rect.width, rect.height));
                assert_eq!(frame.anchor_px, (12 - rect.x as i32, 20 - rect.y as i32));
                let (page, page_width) = &pages[frame.page as usize];
                let (left, top) = frame.position_px;
                for y in 0..rect.height {
                    for x in 0..rect.width {
                        let expected = rendered_values(index, layer, rect.x + x, rect.y + y);
                        let at = ((top + y) * page_width + left + x) as usize * channels;
                        let found = &page[at..at + channels];
                        assert!(
                            are_close(layer, found, &expected),
                            "frame {index}, {layer:?}: {found:?} where {expected:?} was rendered"
                        );
                    }
                }
            }
        }
        sprite
    }

    /// The values of frame `index`'s pixel at `(x, y)` in `layer`, from 0 to 1.
    fn rendered_values(index: u32, layer: SpriteLayer, x: u32, y: u32) -> Vec<f32> {
        let bytes = rendered_pixel(index, layer, x, y);
        Image::from_fn(LayerFormat::of(layer), 1, 1, |_, _| bytes.clone()).values()
    }

    /// Whether a decompressed pixel of `layer` shows the rendered one: compression changes values a little.
    fn are_close(layer: SpriteLayer, found: &[f32], expected: &[f32]) -> bool {
        /// Largest change of a value, and of a normal's direction, in radians.
        const MOST_CHANGE: f32 = 4.0 / 255.0;
        const MOST_TURN_RAD: f32 = 0.02;
        if layer == SpriteLayer::Normal {
            let normal = |values: &[f32]| Vec3::from_slice(values) * 2.0 - Vec3::ONE;
            normal(found).angle_between(normal(expected)) < MOST_TURN_RAD
        } else {
            found
                .iter()
                .zip(expected)
                .all(|(found, expected)| (found - expected).abs() <= MOST_CHANGE)
        }
    }

    #[test]
    fn the_same_frames_pack_into_the_same_bytes() {
        let rendered = TemporaryDirectory::new("pack_twice_rendered");
        render(&rendered, 1);
        let first = TemporaryDirectory::new("pack_twice_first");
        let second = TemporaryDirectory::new("pack_twice_second");
        pack(&rendered, first.path()).expect("the sprite packs");
        pack(&rendered, second.path()).expect("the sprite packs again");
        let files = files(first.path());
        // The description and one page of each layer.
        assert_eq!(files.len(), 1 + SpriteLayer::ALL.len());
        assert_eq!(files, self::files(second.path()));
    }

    #[test]
    fn a_supersampled_render_packs_as_at_its_packed_size() {
        let rendered = TemporaryDirectory::new("pack_packed_size_rendered");
        render(&rendered, 1);
        let supersampled = TemporaryDirectory::new("pack_supersampled_rendered");
        render(&supersampled, 2);
        let first = TemporaryDirectory::new("pack_packed_size");
        let second = TemporaryDirectory::new("pack_supersampled");
        pack(&rendered, first.path()).expect("the sprite packs");
        pack(&supersampled, second.path()).expect("the supersampled sprite packs");
        assert_eq!(files(first.path()), files(second.path()));
    }

    #[test]
    fn a_frame_of_another_size_is_refused_naming_it() {
        let rendered = TemporaryDirectory::new("pack_wrong_size");
        render(&rendered, 1);
        let frame = Path::new("walk").join("orm").join("01_000.png");
        let small = Image::empty(LayerFormat::of(SpriteLayer::Orm), 8, 8);
        rendered.write(&frame, &small.encode());
        let output = rendered.path().join("packed");
        match pack(&rendered, &output) {
            Err(Error::InvalidFrame { path, problem }) => {
                assert_eq!(path, rendered.path().join(frame));
                assert_eq!(problem, "it is 8×8 px, expected 24×24");
            }
            other => panic!("the frame is too small, got {other:?}"),
        }
    }

    #[test]
    fn the_collision_is_carried_and_removed_once_gone() {
        let rendered = TemporaryDirectory::new("pack_collision_rendered");
        render(&rendered, 1);
        let triangle = CollisionTriangle {
            corners: [0, 1, 2],
            surface: 0,
        };
        let mesh = CollisionMesh::new(
            vec!["felt".to_owned()],
            vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            vec![triangle],
        )
        .expect("the mesh is valid");
        rendered.write(Path::new(COLLISION_FILE), &mesh.encode());
        let packed = TemporaryDirectory::new("pack_collision_packed");
        pack(&rendered, packed.path()).expect("the sprite packs");
        let bytes = fs::read(packed.path().join(COLLISION_FILE)).expect("the collision is carried");
        assert_eq!(CollisionMesh::decode(&bytes), Ok(mesh));

        fs::remove_file(rendered.path().join(COLLISION_FILE))
            .expect("the collision can be removed");
        pack(&rendered, packed.path()).expect("the sprite packs again");
        assert!(!packed.path().join(COLLISION_FILE).exists());

        rendered.write(Path::new(COLLISION_FILE), b"FCOL");
        assert!(matches!(
            pack(&rendered, packed.path()),
            Err(Error::Collision(CollisionError::Invalid { .. }))
        ));
    }

    #[test]
    fn the_shadow_mesh_is_carried_and_named_by_the_description() {
        let rendered = TemporaryDirectory::new("pack_shadow_rendered");
        render(&rendered, 1);
        let mesh = ShadowMesh::new(vec![Vec3::ZERO, Vec3::X, Vec3::Y], vec![[0, 1, 2]])
            .expect("the mesh is valid");
        rendered.write(Path::new(PackedSprite::SHADOW_MESH_FILE), &mesh.encode());
        let packed = TemporaryDirectory::new("pack_shadow_packed");
        let has_shadow_mesh = |packed: &TemporaryDirectory| {
            let text = fs::read(packed.path().join(DESCRIPTION_FILE)).expect("described");
            PackedSprite::decode(&text)
                .expect("the description is valid")
                .shadow_mesh
        };
        pack(&rendered, packed.path()).expect("the sprite packs");
        let bytes = fs::read(packed.path().join(PackedSprite::SHADOW_MESH_FILE))
            .expect("the shadow mesh is carried");
        assert_eq!(ShadowMesh::decode(&bytes), Ok(mesh));
        assert!(has_shadow_mesh(&packed));

        fs::remove_file(rendered.path().join(PackedSprite::SHADOW_MESH_FILE))
            .expect("the shadow mesh can be removed");
        pack(&rendered, packed.path()).expect("the sprite packs again");
        assert!(!packed.path().join(PackedSprite::SHADOW_MESH_FILE).exists());
        assert!(!has_shadow_mesh(&packed));

        rendered.write(Path::new(PackedSprite::SHADOW_MESH_FILE), b"FSHM");
        assert!(matches!(
            pack(&rendered, packed.path()),
            Err(Error::InvalidShadow { .. })
        ));
    }

    #[test]
    fn packing_into_the_rendered_directory_is_refused() {
        let rendered = TemporaryDirectory::new("pack_into_itself");
        render(&rendered, 1);
        let result = pack(&rendered, rendered.path());
        assert!(
            matches!(result, Err(Error::OutputIsInput { .. })),
            "{result:?}"
        );
        let description = fs::read_to_string(rendered.path().join(DESCRIPTION_FILE));
        assert_eq!(
            description.expect("the description is left"),
            self::description(1)
        );
    }
}
