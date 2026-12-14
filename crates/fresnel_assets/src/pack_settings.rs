//! A sprite's own pack settings (ADR 0072): `<model>.pack.ron`, next to its Blender model in the game's
//! repository, overriding for that sprite alone how `fresnel_tools` renders and packs it, where the project-wide
//! defaults do not suit it. A model without the file takes the defaults.
//!
//! ```ron
//! PackSettings(
//!     directions: 4,          // the project's `sprite_directions` when left out
//!     mipmaps: 1,             // 0 to 2; 2 when left out
//!     uncompressed: [albedo], // none when left out
//!     shadow: collision,      // object, collision or screen_space; object when left out
//!     decals: false,          // whether decals land on it: static models only when left out
//!     tile_m: (2.0, 2.0),     // the tile it covers of a grid of its like: none when left out
//! )
//! ```
//!
//! A decal's texture (ADR 0081) is a model with `decal: true`: rendered from straight above, from one direction.
//!
//! ```ron
//! PackSettings(decal: true)
//! ```

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::project::MIN_SPRITE_DIRECTIONS;
use crate::settings_file::{self, FileSetting, SettingsFile, SettingsProblem, simplified_path};
use crate::{Error, ShadowCasting, SpriteLayer};

/// What the file is named by, when it names its struct.
const STRUCT_NAME: &str = "PackSettings";
/// Smaller levels of each page when the file does not say: the half and the quarter (ADR 0048).
const DEFAULT_MIPMAPS: u32 = 2;

/// How one sprite is rendered and packed, where it differs from the project's defaults: read from the file
/// [`PackSettings::path_of`] its model, by `fresnel_tools render` and `pack`, and edited by the editor
/// (`docs/asset-pipeline.md#pack-settings`).
///
/// It may hold values out of their range, which [`SettingsFile::problem`] names, and which neither
/// [`PackSettings::load`] nor [`SettingsFile::save`] accept.
#[derive(Clone, Debug, PartialEq)]
pub struct PackSettings {
    /// Directions the sprite is rendered from, evenly spread around it: `None` for the project's
    /// `sprite_directions`. At least 1.
    pub directions: Option<u32>,
    /// Mipmap levels of each atlas page after the full size, each half the previous one's sides: 0 to
    /// [`PackSettings::MAX_MIPMAPS`]. Fewer take less memory, and suit a sprite always seen up close.
    pub mipmaps: u32,
    /// Layers stored uncompressed, which compression changes too much (fine text, sharp detail): some of
    /// [`PackSettings::COMPRESSED_COLOR_LAYERS`], in the order of [`SpriteLayer::ALL`]. Each takes four times the
    /// memory of its compressed form.
    pub uncompressed: Vec<SpriteLayer>,
    /// What casts the shadows of the model, if static: the render exports its shadow mesh and marks what that
    /// stands for.
    pub shadow: ShadowCasting,
    /// Whether decals land on the sprite (ADR 0081): `None` for its model's default, static models taking them and
    /// animated ones (characters) not ([`PackedSprite::takes_decals`](crate::PackedSprite::takes_decals)).
    pub decals: Option<bool>,
    /// Whether the model is a decal's texture (ADR 0081): rendered from straight above, from one direction, its
    /// albedo's alpha graded; drawn by decals, never as a sprite.
    pub decal: bool,
    /// Whether the decal flattens what it lies on (ADR 0084): its relief replaces the surface's instead of being
    /// laid over it, as still water levels the stone under it. Only a [decal](Self::decal)'s.
    pub flattens: bool,
    /// The tile the model covers of a grid of its like (a floor's flags, a lane's piece): its sides along the
    /// model's X and Y, in meters, centered on its origin, each above 0. `None` for a model that is not laid edge
    /// to edge with others. What the model shows beyond its tile, so that no gap opens between two of them, is
    /// packed a little farther from the camera, and never shows before the neighbor it reaches under
    /// (`docs/asset-pipeline.md#tiles`).
    pub tile_m: Option<(f32, f32)>,
}

impl Default for PackSettings {
    /// The project's directions, two mipmap levels, every layer compressed, shadows cast by the object: how a
    /// sprite without its own settings is rendered and packed.
    fn default() -> Self {
        Self {
            directions: None,
            mipmaps: DEFAULT_MIPMAPS,
            uncompressed: Vec::new(),
            shadow: ShadowCasting::default(),
            decals: None,
            decal: false,
            flattens: false,
            tile_m: None,
        }
    }
}

impl PackSettings {
    /// Most mipmap levels after the full size: frames start on the corner of a 4 × 4 pixel block, which is one
    /// pixel of the quarter size; a smaller level would split pixels between frames.
    pub const MAX_MIPMAPS: u32 = 2;
    /// The layers stored in a lossy compressed format of colors (BC7) that may be kept uncompressed instead.
    /// Normals are already stored uncompressed; depths stay in BC4.
    pub const COMPRESSED_COLOR_LAYERS: [SpriteLayer; 3] =
        [SpriteLayer::Albedo, SpriteLayer::Orm, SpriteLayer::Emission];
    /// What ends the name of a pack settings file, which replaces the model's own extension.
    pub const EXTENSION: &'static str = "pack.ron";

    /// Where the pack settings of the Blender model at `model` lie: next to it, named after it,
    /// `hero.blend` giving `hero.pack.ron`.
    #[must_use]
    pub fn path_of(model: &Path) -> PathBuf {
        model.with_extension(Self::EXTENSION)
    }

    /// Where the model whose path from the game's root is `model` (`art/hero.blend`, `/`-separated, as the tools
    /// record it) lies, in a game whose root is `root`: a model outside the root reads `target/kit/cup.blend`, not
    /// `content/../target/kit/cup.blend` ([`simplified_path`]).
    #[must_use]
    pub fn model_at(root: &Path, model: &str) -> PathBuf {
        simplified_path(&root.join(model))
    }

    /// Reads the pack settings file at `path`, a path on disk, and checks them: the defaults if there is no file.
    ///
    /// # Errors
    ///
    /// [`Error::ReadSettings`] if the file cannot be read, [`Error::InvalidPackSettings`] if it is not valid: not
    /// RON, a field the settings do not have (a misspelled one), a value of the wrong type or out of its range.
    pub fn load(path: &Path) -> Result<Self, Error> {
        let settings = Self::read(path)?;
        match settings.first_problem() {
            Some(problem) => Err(Error::InvalidPackSettings {
                path: path.to_owned(),
                problem,
            }),
            None => Ok(settings),
        }
    }

    /// The directions the sprite is rendered from, in a project rendering sprites from `project_directions`: one
    /// for a [decal](Self::decal), seen from straight above whatever its directions say.
    #[must_use]
    pub fn directions_or(&self, project_directions: u32) -> u32 {
        if self.decal {
            return 1;
        }
        self.directions.unwrap_or(project_directions)
    }

    /// Levels of each atlas page: the full size and its mipmaps.
    #[must_use]
    pub fn levels(&self) -> u32 {
        self.mipmaps + 1
    }

    /// Whether `layer` is stored uncompressed.
    #[must_use]
    pub fn is_uncompressed(&self, layer: SpriteLayer) -> bool {
        self.uncompressed.contains(&layer)
    }

    /// Stores `layer` uncompressed or not, keeping [`PackSettings::uncompressed`] in the order of
    /// [`SpriteLayer::ALL`].
    pub fn set_uncompressed(&mut self, layer: SpriteLayer, is_uncompressed: bool) {
        self.uncompressed.retain(|&kept| kept != layer);
        if is_uncompressed {
            self.uncompressed.push(layer);
        }
        self.uncompressed.sort_by_key(|&kept| layer_order(kept));
    }

    /// The file's text after its heading: each setting given, with its meaning as a comment above it.
    fn body(&self) -> String {
        settings_file::body(
            STRUCT_NAME,
            PackSetting::ALL.map(|setting| (setting, self.written_value(setting))),
        )
    }

    /// The value of `setting`, as the file writes it: `None` for directions left to the project.
    fn written_value(&self, setting: PackSetting) -> Option<String> {
        match setting {
            PackSetting::Directions => self.directions.map(|directions| directions.to_string()),
            PackSetting::Mipmaps => Some(self.mipmaps.to_string()),
            PackSetting::Uncompressed => {
                let names: Vec<_> = self.uncompressed.iter().map(|layer| layer.name()).collect();
                Some(format!("[{}]", names.join(", ")))
            }
            PackSetting::Shadow => Some(self.shadow.name().to_owned()),
            PackSetting::Decals => self.decals.map(|decals| decals.to_string()),
            PackSetting::Decal => self.decal.then(|| self.decal.to_string()),
            PackSetting::Flattens => self.flattens.then(|| self.flattens.to_string()),
            PackSetting::Tile => self.tile_m.map(|(x, y)| format!("({x:?}, {y:?})")),
        }
    }
}

impl SettingsFile for PackSettings {
    type Setting = PackSetting;

    const SETTINGS: &'static [PackSetting] = &PackSetting::ALL;

    /// Reads the pack settings file at `path`, a path on disk, without checking the values' ranges: the defaults
    /// if there is no file. A setting the file leaves out takes its default value.
    ///
    /// # Errors
    ///
    /// [`Error::ReadSettings`] if the file is there but cannot be read, [`Error::InvalidPackSettings`] if it is
    /// not RON, holds a field the settings do not have (a misspelled one, a layer that cannot be uncompressed), or
    /// a value of the wrong type.
    fn read(path: &Path) -> Result<Self, Error> {
        let Some(text) = settings_file::read_text(path)? else {
            return Ok(Self::default());
        };
        parse(&text).map_err(|problem| Error::InvalidPackSettings {
            path: path.to_owned(),
            problem,
        })
    }

    fn problem(&self, setting: PackSetting) -> Option<SettingsProblem<PackSetting>> {
        let is_valid = match setting {
            PackSetting::Directions => self
                .directions
                .is_none_or(|directions| directions >= MIN_SPRITE_DIRECTIONS),
            PackSetting::Mipmaps => self.mipmaps <= Self::MAX_MIPMAPS,
            PackSetting::Uncompressed => self
                .uncompressed
                .iter()
                .all(|layer| Self::COMPRESSED_COLOR_LAYERS.contains(layer)),
            // Every way to cast is valid: the file names only those it can read; so is either truth.
            PackSetting::Shadow | PackSetting::Decals | PackSetting::Decal => true,
            // Only a decal's texture lies on a surface.
            PackSetting::Flattens => self.decal || !self.flattens,
            PackSetting::Tile => self
                .tile_m
                .is_none_or(|(x, y)| [x, y].iter().all(|side| side.is_finite() && *side > 0.0)),
        };
        (!is_valid).then(|| SettingsProblem::OutOfRange {
            setting,
            value: self.written_value(setting).unwrap_or_default(),
        })
    }

    /// Writes the settings to the file at `path` as it is written by hand: the comment lines heading the file
    /// there are kept, then each setting is written, its [meaning](FileSetting::meaning) as a comment above it;
    /// directions left to the project are left out.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidPackSettings`] if a setting is not valid, and nothing is written; [`Error::ReadSettings`]
    /// if the file there cannot be read for its heading comments (a file not there yet has none);
    /// [`Error::WriteSettings`] if it cannot be written.
    fn save(&self, path: &Path) -> Result<(), Error> {
        if let Some(problem) = self.first_problem() {
            return Err(Error::InvalidPackSettings {
                path: path.to_owned(),
                problem,
            });
        }
        settings_file::write_keeping_heading(path, &self.body())
    }
}

/// A setting of a pack settings file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PackSetting {
    /// Directions the sprite is rendered from.
    Directions,
    /// Mipmap levels after the full size.
    Mipmaps,
    /// Layers stored uncompressed.
    Uncompressed,
    /// What casts the model's shadows.
    Shadow,
    /// Whether decals land on the sprite.
    Decals,
    /// Whether the model is a decal's texture.
    Decal,
    /// Whether the decal flattens what it lies on.
    Flattens,
    /// The tile the model covers of a grid of its like.
    Tile,
}

impl PackSetting {
    /// Every setting, in the order the file writes them.
    pub const ALL: [Self; 8] = [
        Self::Directions,
        Self::Mipmaps,
        Self::Uncompressed,
        Self::Shadow,
        Self::Decals,
        Self::Decal,
        Self::Flattens,
        Self::Tile,
    ];
}

impl FileSetting for PackSetting {
    fn name(self) -> &'static str {
        match self {
            Self::Directions => "directions",
            Self::Mipmaps => "mipmaps",
            Self::Uncompressed => "uncompressed",
            Self::Shadow => "shadow",
            Self::Decals => "decals",
            Self::Decal => "decal",
            Self::Flattens => "flattens",
            Self::Tile => "tile_m",
        }
    }

    fn meaning(self) -> &'static str {
        match self {
            Self::Directions => {
                "Directions the sprite is rendered from, evenly spread around it: the project's when left out."
            }
            Self::Mipmaps => {
                "Smaller levels of each page, each half the previous one, read where the sprite is drawn smaller: \
                 0 to 2. Fewer take less memory."
            }
            Self::Uncompressed => {
                "Layers kept uncompressed, which compression changes too much: albedo, orm, emission. Each takes \
                 four times the memory."
            }
            Self::Shadow => {
                "What casts the shadows of a static model: object (what it renders and collides, its Decor in \
                 screen space), collision (its collision, for all of it) or screen_space (its sprite, as far as \
                 the camera sees)."
            }
            Self::Decals => {
                "Whether decals land on the sprite: static models take them and animated ones (characters) do \
                 not when left out."
            }
            Self::Decal => {
                "Whether the model is a decal's texture: rendered from straight above, from one direction, its \
                 alpha graded."
            }
            Self::Flattens => {
                "Whether the decal flattens what it lies on: its relief replaces the surface's, as still water \
                 levels the stone under it, instead of being laid over it."
            }
            Self::Tile => {
                "The tile the model covers of a grid of its like, its sides along X and Y in meters, centered on \
                 its origin: what it shows beyond never shows before its neighbors. None when left out."
            }
        }
    }

    fn expected(self) -> &'static str {
        match self {
            Self::Directions => "at least 1",
            Self::Mipmaps => "between 0 and 2",
            Self::Uncompressed => "among albedo, orm and emission",
            Self::Shadow => "object, collision or screen_space",
            Self::Decals | Self::Decal => "true or false",
            Self::Flattens => "true for a decal's texture only",
            Self::Tile => "two sides above 0",
        }
    }
}

/// The file as written: every setting may be left out. Named like the settings, so that a file may start with
/// `PackSettings(`.
#[derive(Deserialize)]
#[serde(rename = "PackSettings", deny_unknown_fields)]
struct WrittenSettings {
    #[serde(default)]
    directions: Option<u32>,
    #[serde(default = "default_mipmaps")]
    mipmaps: u32,
    #[serde(default)]
    uncompressed: Vec<WrittenLayer>,
    #[serde(default)]
    shadow: ShadowCasting,
    #[serde(default)]
    decals: Option<bool>,
    #[serde(default)]
    decal: bool,
    #[serde(default)]
    flattens: bool,
    #[serde(default)]
    tile_m: Option<(f32, f32)>,
}

fn default_mipmaps() -> u32 {
    DEFAULT_MIPMAPS
}

/// A layer the file may keep uncompressed, as it names it: only these are accepted, a misspelled or another
/// layer being refused with its line.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WrittenLayer {
    Albedo,
    Orm,
    Emission,
}

impl From<WrittenLayer> for SpriteLayer {
    fn from(layer: WrittenLayer) -> Self {
        match layer {
            WrittenLayer::Albedo => Self::Albedo,
            WrittenLayer::Orm => Self::Orm,
            WrittenLayer::Emission => Self::Emission,
        }
    }
}

/// Where `layer` lies in [`SpriteLayer::ALL`].
fn layer_order(layer: SpriteLayer) -> usize {
    SpriteLayer::ALL
        .iter()
        .position(|&each| each == layer)
        .expect("every layer is listed")
}

/// Reads the settings from the text of a pack settings file, without checking their ranges. A layer listed twice
/// is kept once.
fn parse(text: &str) -> Result<PackSettings, SettingsProblem<PackSetting>> {
    let written: WrittenSettings = settings_file::parse(text)?;
    let mut settings = PackSettings {
        directions: written.directions,
        mipmaps: written.mipmaps,
        uncompressed: Vec::new(),
        shadow: written.shadow,
        decals: written.decals,
        decal: written.decal,
        flattens: written.flattens,
        tile_m: written.tile_m,
    };
    for layer in written.uncompressed {
        settings.set_uncompressed(layer.into(), true);
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file as written by hand, as saving writes it: heading comments, each setting under its meaning.
    const HAND_WRITTEN: &str = "\
// The sign: its text compresses badly.

PackSettings(
    // Directions the sprite is rendered from, evenly spread around it: the project's when left out.
    directions: 4,
    // Smaller levels of each page, each half the previous one, read where the sprite is drawn smaller: 0 to 2. \
Fewer take less memory.
    mipmaps: 1,
    // Layers kept uncompressed, which compression changes too much: albedo, orm, emission. Each takes four \
times the memory.
    uncompressed: [albedo, emission],
    // What casts the shadows of a static model: object (what it renders and collides, its Decor in screen \
space), collision (its collision, for all of it) or screen_space (its sprite, as far as the camera sees).
    shadow: collision,
    // Whether decals land on the sprite: static models take them and animated ones (characters) do not when left \
out.
    decals: false,
)
";

    fn parse_ok(text: &str) -> PackSettings {
        parse(text).expect("the test file is valid")
    }

    /// Asserts that `text` has a syntax problem at line `expected_line`, and returns its message.
    fn syntax_problem_at(text: &str, expected_line: usize) -> String {
        match parse(text) {
            Err(SettingsProblem::Syntax { line, message, .. }) => {
                assert_eq!(line, expected_line, "{message}");
                message
            }
            other => panic!("expected a syntax problem, got {other:?}"),
        }
    }

    #[test]
    fn every_setting_is_read() {
        let settings = parse_ok(HAND_WRITTEN);
        assert_eq!(
            settings,
            PackSettings {
                directions: Some(4),
                mipmaps: 1,
                uncompressed: vec![SpriteLayer::Albedo, SpriteLayer::Emission],
                shadow: ShadowCasting::Collision,
                decals: Some(false),
                decal: false,
                flattens: false,
                tile_m: None,
            }
        );
        assert_eq!(settings.first_problem(), None);
        assert_eq!(settings.directions_or(8), 4);
        assert_eq!(settings.levels(), 2);
    }

    #[test]
    fn settings_left_out_take_the_defaults() {
        let settings = parse_ok("()");
        assert_eq!(settings, PackSettings::default());
        assert_eq!(settings.directions_or(8), 8);
        assert_eq!(settings.levels(), 3);
        assert!(!settings.is_uncompressed(SpriteLayer::Albedo));
    }

    #[test]
    fn layers_are_kept_once_in_the_order_of_every_layer() {
        let settings = parse_ok("(uncompressed: [emission, albedo, emission])");
        assert_eq!(
            settings.uncompressed,
            [SpriteLayer::Albedo, SpriteLayer::Emission]
        );
    }

    #[test]
    fn a_misspelled_setting_is_refused_with_its_line() {
        let message = syntax_problem_at("(\n    mipmap: 1,\n)", 2);
        assert!(message.contains("`mipmap`"), "{message}");
        assert!(message.contains("`mipmaps`"), "{message}");
    }

    #[test]
    fn a_layer_that_cannot_be_uncompressed_is_refused_with_its_line() {
        let message = syntax_problem_at("(\n    uncompressed: [orm, normal],\n)", 2);
        assert!(message.contains("normal"), "{message}");
        assert!(message.contains("emission"), "{message}");
    }

    #[test]
    fn an_unknown_way_to_cast_shadows_is_refused_with_its_line() {
        let message = syntax_problem_at("(\n    shadow: sprite,\n)", 2);
        assert!(message.contains("sprite"), "{message}");
        assert!(message.contains("screen_space"), "{message}");
    }

    #[test]
    fn values_out_of_range_are_refused_naming_the_setting() {
        let cases = [
            ("(directions: 0)", "`directions` is 0, expected at least 1"),
            ("(mipmaps: 3)", "`mipmaps` is 3, expected between 0 and 2"),
        ];
        for (text, expected) in cases {
            let problem = parse_ok(text).first_problem().expect("out of range");
            assert_eq!(problem.to_string(), expected);
        }
        let normals = PackSettings {
            uncompressed: vec![SpriteLayer::Normal],
            ..PackSettings::default()
        };
        assert_eq!(
            normals
                .problem(PackSetting::Uncompressed)
                .map(|problem| problem.to_string()),
            Some("`uncompressed` is [normal], expected among albedo, orm and emission".to_owned())
        );
    }

    #[test]
    fn a_file_is_written_as_by_hand_keeping_its_heading() {
        let settings = parse_ok(HAND_WRITTEN);
        let heading = settings_file::heading(HAND_WRITTEN);
        assert_eq!(format!("{heading}{}", settings.body()), HAND_WRITTEN);
    }

    #[test]
    fn a_decal_is_seen_from_one_direction_and_written_only_when_one() {
        let decal = parse_ok("(directions: 8, decal: true)");
        assert!(decal.decal);
        assert_eq!(decal.directions_or(16), 1);
        assert!(decal.body().contains("decal: true"), "{}", decal.body());
        let sprite = PackSettings::default();
        assert!(!sprite.body().contains("decal"), "{}", sprite.body());
    }

    #[test]
    fn only_a_decal_flattens_what_it_lies_on() {
        let puddle = parse_ok("(decal: true, flattens: true)");
        assert!(puddle.flattens);
        assert_eq!(puddle.first_problem(), None);
        assert!(
            puddle.body().contains("flattens: true"),
            "{}",
            puddle.body()
        );
        let scorch = parse_ok("(decal: true)");
        assert!(!scorch.flattens);
        assert!(!scorch.body().contains("flattens"), "{}", scorch.body());
        let sprite = parse_ok("(flattens: true)");
        assert!(matches!(
            sprite.first_problem(),
            Some(SettingsProblem::OutOfRange {
                setting: PackSetting::Flattens,
                ..
            })
        ));
    }

    #[test]
    fn a_tile_is_read_written_back_and_refused_without_two_sides_above_zero() {
        let tile = parse_ok("(tile_m: (2.0, 1.5))");
        assert_eq!(tile.tile_m, Some((2.0, 1.5)));
        assert_eq!(tile.first_problem(), None);
        assert!(
            tile.body().contains("tile_m: (2.0, 1.5)"),
            "{}",
            tile.body()
        );
        assert_eq!(parse_ok(&tile.body()), tile);
        assert!(!PackSettings::default().body().contains("tile_m"));
        let flat = parse_ok("(tile_m: (2.0, 0.0))");
        assert_eq!(
            flat.first_problem().map(|problem| problem.to_string()),
            Some("`tile_m` is (2.0, 0.0), expected two sides above 0".to_owned())
        );
    }

    #[test]
    fn directions_left_to_the_project_are_left_out_of_the_file() {
        let settings = PackSettings::default();
        let text = settings.body();
        assert!(!text.contains("directions"), "{text}");
        assert_eq!(parse_ok(&text), settings);
    }

    #[test]
    fn a_model_is_placed_from_the_root_without_needless_climbs() {
        assert_eq!(
            PackSettings::model_at(Path::new("game"), "art/sign.blend"),
            Path::new("game/art/sign.blend")
        );
        assert_eq!(
            PackSettings::model_at(Path::new("crates/content"), "../../target/kit/cup.blend"),
            Path::new("target/kit/cup.blend")
        );
        assert_eq!(
            PackSettings::model_at(Path::new(""), "../art/sign.blend"),
            Path::new("../art/sign.blend")
        );
    }

    #[test]
    fn the_file_is_named_after_the_model() {
        assert_eq!(
            PackSettings::path_of(Path::new("art/props/sign.blend")),
            Path::new("art/props/sign.pack.ron")
        );
    }

    #[test]
    fn setting_a_layer_twice_keeps_it_once() {
        let mut settings = PackSettings::default();
        settings.set_uncompressed(SpriteLayer::Orm, true);
        settings.set_uncompressed(SpriteLayer::Albedo, true);
        settings.set_uncompressed(SpriteLayer::Orm, true);
        assert_eq!(
            settings.uncompressed,
            [SpriteLayer::Albedo, SpriteLayer::Orm]
        );
        settings.set_uncompressed(SpriteLayer::Albedo, false);
        assert_eq!(settings.uncompressed, [SpriteLayer::Orm]);
    }
}
