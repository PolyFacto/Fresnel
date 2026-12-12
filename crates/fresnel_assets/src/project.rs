//! A game's project settings: the values the engine and the asset tools must agree on, read from one RON file
//! (ADR 0036), and written back to it as it is written by hand by the editor's panel (ADR 0071).

use std::fs;
use std::ops::RangeInclusive;
use std::path::Path;

use fresnel_ecs::Resource;
use serde::Deserialize;

use crate::Error;
use crate::settings_file::{self, FileSetting, SettingsFile, SettingsProblem};

/// Camera elevation when the file does not give it, in degrees: 2:1 dimetric, the classic "game isometric".
const DEFAULT_CAMERA_ELEVATION_DEG: f32 = 30.0;
/// Camera yaw when the file does not give it, in degrees: facing +X+Y.
const DEFAULT_CAMERA_YAW_DEG: f32 = 45.0;
/// Directions each sprite is rendered from when the file does not give it: every 45°.
const DEFAULT_SPRITE_DIRECTIONS: u32 = 8;
/// Pixels of a pre-rendered sprite per meter of the world when the file does not give it: a character of 1.8 m
/// is about 115 pixels high, sharp at 1080p.
const DEFAULT_PIXELS_PER_METER: f32 = 64.0;

/// Camera elevations the file accepts, in degrees: from along the ground (side view) to straight down (top-down).
pub const CAMERA_ELEVATION_RANGE_DEG: RangeInclusive<f32> = 0.0..=90.0;
/// Fewest directions a sprite is rendered from: one, facing the camera.
pub(crate) const MIN_SPRITE_DIRECTIONS: u32 = 1;

/// What the file is named by, when it names its struct.
const STRUCT_NAME: &str = "ProjectSettings";

/// A game's project settings: what the engine and the asset tools must agree on, read from the game's
/// `project.ron` (ADR 0036, `docs/asset-pipeline.md#project-settings`).
///
/// It is also a resource of the world, which games insert once loaded: the renderer reads the sprites' pixels per
/// meter from it.
///
/// The file lies at the root of the game's repository, next to its content, not in it: a mod cannot change the
/// angle the game's sprites were rendered at. Angles are written in degrees in the file, and held in radians here,
/// like every angle of the engine. [`ProjectFile`] holds them as the file writes them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectSettings {
    /// How far the camera looks down, in radians: 0 looks along the ground (side view), π/2 straight down
    /// (top-down view). Sprites are rendered at this angle.
    pub camera_elevation: f32,
    /// Where the camera faces, in radians, like a compass heading seen from above: 0 faces +Y, π/2 faces +X.
    pub camera_yaw: f32,
    /// Directions each sprite is rendered from, evenly spread around it: at least 1.
    pub sprite_directions: u32,
    /// Pixels of a pre-rendered sprite per meter of the world: above 0.
    pub pixels_per_meter: f32,
}

impl Resource for ProjectSettings {}

impl Default for ProjectSettings {
    /// 2:1 dimetric (30° down, facing +X+Y), 8 directions, 64 pixels per meter.
    fn default() -> Self {
        Self {
            camera_elevation: DEFAULT_CAMERA_ELEVATION_DEG.to_radians(),
            camera_yaw: DEFAULT_CAMERA_YAW_DEG.to_radians(),
            sprite_directions: DEFAULT_SPRITE_DIRECTIONS,
            pixels_per_meter: DEFAULT_PIXELS_PER_METER,
        }
    }
}

impl ProjectSettings {
    /// Reads the project settings file at `path`, a path on disk (the file is not content: it is never read
    /// through the virtual file system). A setting the file leaves out takes its default value, with a warning
    /// naming it.
    ///
    /// # Errors
    ///
    /// [`Error::ReadSettings`] if the file cannot be read, [`Error::InvalidProjectSettings`] if it is not
    /// valid: not RON, a field the settings do not have (a misspelled one), a value of the wrong type or out of
    /// its range.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        ProjectFile::read(path)?
            .settings()
            .map_err(|problem| Error::InvalidProjectSettings {
                path: path.to_owned(),
                problem,
            })
    }
}

/// A setting of the project settings file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Setting {
    /// How far the camera looks down, in degrees.
    CameraElevation,
    /// Where the camera faces, in degrees.
    CameraYaw,
    /// Directions each sprite is rendered from.
    SpriteDirections,
    /// Pixels of a pre-rendered sprite per meter of the world.
    PixelsPerMeter,
}

impl Setting {
    /// Every setting, in the order the file writes them.
    pub const ALL: [Self; 4] = [
        Self::CameraElevation,
        Self::CameraYaw,
        Self::SpriteDirections,
        Self::PixelsPerMeter,
    ];
}

impl FileSetting for Setting {
    fn name(self) -> &'static str {
        match self {
            Self::CameraElevation => "camera_elevation_deg",
            Self::CameraYaw => "camera_yaw_deg",
            Self::SpriteDirections => "sprite_directions",
            Self::PixelsPerMeter => "pixels_per_meter",
        }
    }

    fn meaning(self) -> &'static str {
        match self {
            Self::CameraElevation => {
                "Degrees down from the horizon: 0 is a side view, 90 straight down. 30 is 2:1 dimetric."
            }
            Self::CameraYaw => {
                "Compass heading of the camera, in degrees: 0 faces +Y, 90 faces +X."
            }
            Self::SpriteDirections => {
                "Directions each sprite is rendered from in Blender, evenly spread around it."
            }
            Self::PixelsPerMeter => "Pixels of a pre-rendered sprite per meter of the world.",
        }
    }

    fn expected(self) -> &'static str {
        match self {
            Self::CameraElevation => "between 0 and 90",
            Self::CameraYaw => "a number",
            Self::SpriteDirections => "at least 1",
            Self::PixelsPerMeter => "above 0",
        }
    }
}

/// The project settings as the file writes them: angles in degrees, every setting given. What the editor's panel
/// edits (ADR 0071): it may hold values out of their range, which [`SettingsFile::problem`] names, and which
/// neither [`ProjectFile::settings`] nor [`SettingsFile::save`] accept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectFile {
    /// How far the camera looks down, in degrees: 0 looks along the ground (side view), 90 straight down.
    pub camera_elevation_deg: f32,
    /// Where the camera faces, in degrees, like a compass heading seen from above: 0 faces +Y, 90 faces +X.
    pub camera_yaw_deg: f32,
    /// Directions each sprite is rendered from, evenly spread around it.
    pub sprite_directions: u32,
    /// Pixels of a pre-rendered sprite per meter of the world.
    pub pixels_per_meter: f32,
}

impl Default for ProjectFile {
    /// The settings a file leaving them all out gives: those of [`ProjectSettings::default`].
    fn default() -> Self {
        Self {
            camera_elevation_deg: DEFAULT_CAMERA_ELEVATION_DEG,
            camera_yaw_deg: DEFAULT_CAMERA_YAW_DEG,
            sprite_directions: DEFAULT_SPRITE_DIRECTIONS,
            pixels_per_meter: DEFAULT_PIXELS_PER_METER,
        }
    }
}

impl SettingsFile for ProjectFile {
    type Setting = Setting;

    const SETTINGS: &'static [Setting] = &Setting::ALL;

    /// Reads the project settings file at `path`, a path on disk, without checking the values' ranges. A setting
    /// the file leaves out takes its default value, with a warning naming it.
    ///
    /// # Errors
    ///
    /// [`Error::ReadSettings`] if the file cannot be read, [`Error::InvalidProjectSettings`] if it is not RON,
    /// holds a field the settings do not have (a misspelled one), or a value of the wrong type.
    fn read(path: &Path) -> Result<Self, Error> {
        let text = fs::read_to_string(path).map_err(|source| Error::ReadSettings {
            path: path.to_owned(),
            source,
        })?;
        let parsed = parse(&text).map_err(|problem| Error::InvalidProjectSettings {
            path: path.to_owned(),
            problem,
        })?;
        let defaults = Self::default();
        for setting in parsed.defaulted {
            fresnel_core::warn!(
                "project settings `{}`: `{}` missing, using {}",
                path.display(),
                setting.name(),
                defaults.written_value(setting)
            );
        }
        Ok(parsed.file)
    }

    fn problem(&self, setting: Setting) -> Option<SettingsProblem<Setting>> {
        let is_valid = match setting {
            Setting::CameraElevation => {
                CAMERA_ELEVATION_RANGE_DEG.contains(&self.camera_elevation_deg)
            }
            Setting::CameraYaw => self.camera_yaw_deg.is_finite(),
            Setting::SpriteDirections => self.sprite_directions >= MIN_SPRITE_DIRECTIONS,
            Setting::PixelsPerMeter => {
                self.pixels_per_meter.is_finite() && self.pixels_per_meter > 0.0
            }
        };
        (!is_valid).then(|| SettingsProblem::OutOfRange {
            setting,
            value: self.written_value(setting),
        })
    }

    /// Writes the settings to the file at `path` as it is written by hand: the comment lines heading the file
    /// there are kept, then each setting is written, its [meaning](FileSetting::meaning) as a comment above it.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidProjectSettings`] if a setting is not valid, and nothing is written;
    /// [`Error::ReadSettings`] if the file there cannot be read for its heading comments (a file not there yet has
    /// none); [`Error::WriteSettings`] if it cannot be written.
    fn save(&self, path: &Path) -> Result<(), Error> {
        self.settings()
            .map_err(|problem| Error::InvalidProjectSettings {
                path: path.to_owned(),
                problem,
            })?;
        settings_file::write_keeping_heading(path, &self.body())
    }
}

impl ProjectFile {
    /// The settings the engine holds: angles in radians.
    ///
    /// # Errors
    ///
    /// The first setting's [`problem`](SettingsFile::problem), in the file's order, if one is not valid.
    pub fn settings(&self) -> Result<ProjectSettings, SettingsProblem<Setting>> {
        if let Some(problem) = self.first_problem() {
            return Err(problem);
        }
        Ok(ProjectSettings {
            camera_elevation: self.camera_elevation_deg.to_radians(),
            camera_yaw: self.camera_yaw_deg.to_radians(),
            sprite_directions: self.sprite_directions,
            pixels_per_meter: self.pixels_per_meter,
        })
    }

    /// The file's text after its heading: each setting with its meaning as a comment above it.
    fn body(&self) -> String {
        settings_file::body(
            STRUCT_NAME,
            Setting::ALL.map(|setting| (setting, Some(self.written_value(setting)))),
        )
    }

    /// The value of `setting`, as the file writes it: a number of degrees or meters always with its decimal
    /// point (`30.0`), as RON reads it back exactly.
    fn written_value(&self, setting: Setting) -> String {
        match setting {
            Setting::CameraElevation => format!("{:?}", self.camera_elevation_deg),
            Setting::CameraYaw => format!("{:?}", self.camera_yaw_deg),
            Setting::SpriteDirections => self.sprite_directions.to_string(),
            Setting::PixelsPerMeter => format!("{:?}", self.pixels_per_meter),
        }
    }
}

/// The file as written: every setting may be left out. Named like the settings, so that a file may start with
/// `ProjectSettings(`.
#[derive(Default, Deserialize)]
#[serde(rename = "ProjectSettings", default, deny_unknown_fields)]
struct WrittenSettings {
    camera_elevation_deg: Option<f32>,
    camera_yaw_deg: Option<f32>,
    sprite_directions: Option<u32>,
    pixels_per_meter: Option<f32>,
}

/// Settings read from a file, and those it left out, which took their default value.
#[derive(Debug)]
struct Parsed {
    file: ProjectFile,
    defaulted: Vec<Setting>,
}

/// Reads the settings from the text of a project settings file, without checking their ranges.
fn parse(text: &str) -> Result<Parsed, SettingsProblem<Setting>> {
    let written: WrittenSettings = settings_file::parse(text)?;
    let given = [
        written.camera_elevation_deg.is_some(),
        written.camera_yaw_deg.is_some(),
        written.sprite_directions.is_some(),
        written.pixels_per_meter.is_some(),
    ];
    let defaulted = Setting::ALL
        .into_iter()
        .zip(given)
        .filter_map(|(setting, is_given)| (!is_given).then_some(setting))
        .collect();
    let defaults = ProjectFile::default();
    Ok(Parsed {
        file: ProjectFile {
            camera_elevation_deg: written
                .camera_elevation_deg
                .unwrap_or(defaults.camera_elevation_deg),
            camera_yaw_deg: written.camera_yaw_deg.unwrap_or(defaults.camera_yaw_deg),
            sprite_directions: written
                .sprite_directions
                .unwrap_or(defaults.sprite_directions),
            pixels_per_meter: written
                .pixels_per_meter
                .unwrap_or(defaults.pixels_per_meter),
        },
        defaulted,
    })
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6};

    use super::*;

    /// Largest rounding error accepted on angles converted from degrees, in radians.
    const TOLERANCE: f32 = 1e-6;

    /// A file giving every setting, none of them its default.
    const FULL: &str = "(
        camera_elevation_deg: 90.0,
        camera_yaw_deg: 0.0,
        sprite_directions: 16,
        pixels_per_meter: 100.0,
    )";

    /// A file as written by hand, as saving writes it: heading comments, each setting under its meaning.
    const HAND_WRITTEN: &str = "\
// The game's project settings.
// Render the sprites with them.

ProjectSettings(
    // Degrees down from the horizon: 0 is a side view, 90 straight down. 30 is 2:1 dimetric.
    camera_elevation_deg: 35.264,
    // Compass heading of the camera, in degrees: 0 faces +Y, 90 faces +X.
    camera_yaw_deg: -45.0,
    // Directions each sprite is rendered from in Blender, evenly spread around it.
    sprite_directions: 4,
    // Pixels of a pre-rendered sprite per meter of the world.
    pixels_per_meter: 128.0,
)
";

    fn parse_ok(text: &str) -> Parsed {
        parse(text).expect("the test file is valid")
    }

    fn settings_of(text: &str) -> Result<ProjectSettings, SettingsProblem<Setting>> {
        parse_ok(text).file.settings()
    }

    fn assert_out_of_range(text: &str, expected_setting: Setting) {
        match settings_of(text) {
            Err(SettingsProblem::OutOfRange { setting, .. }) => {
                assert_eq!(setting, expected_setting);
            }
            other => panic!("expected `{expected_setting:?}` out of range, got {other:?}"),
        }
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
    fn every_setting_is_read_with_angles_in_radians() {
        let parsed = parse_ok(FULL);
        assert!(parsed.defaulted.is_empty(), "{:?}", parsed.defaulted);
        let settings = parsed.file.settings().expect("the values are in range");
        assert!((settings.camera_elevation - FRAC_PI_2).abs() < TOLERANCE);
        assert!(settings.camera_yaw.abs() < TOLERANCE);
        assert_eq!(settings.sprite_directions, 16);
        assert!((settings.pixels_per_meter - 100.0).abs() < f32::EPSILON);
    }

    #[test]
    fn defaults_are_dimetric_eight_directions_sixty_four_pixels_per_meter() {
        let settings = ProjectSettings::default();
        assert!((settings.camera_elevation - FRAC_PI_6).abs() < TOLERANCE);
        assert!((settings.camera_yaw - FRAC_PI_4).abs() < TOLERANCE);
        assert_eq!(settings.sprite_directions, 8);
        assert!((settings.pixels_per_meter - 64.0).abs() < f32::EPSILON);
        assert_eq!(ProjectFile::default().settings(), Ok(settings));
    }

    #[test]
    fn an_empty_file_gives_the_defaults_and_names_each_setting_left_out() {
        let parsed = parse_ok("()");
        assert_eq!(parsed.file, ProjectFile::default());
        assert_eq!(parsed.defaulted, Setting::ALL);
    }

    #[test]
    fn a_setting_left_out_takes_its_default_and_the_others_their_value() {
        let parsed = parse_ok("(camera_elevation_deg: 45.0, sprite_directions: 4)");
        assert_eq!(
            parsed.defaulted,
            [Setting::CameraYaw, Setting::PixelsPerMeter]
        );
        let defaults = ProjectFile::default();
        assert_eq!(defaults.written_value(Setting::CameraYaw), "45.0");
        assert_eq!(defaults.written_value(Setting::PixelsPerMeter), "64.0");
        let settings = parsed.file.settings().expect("the values are in range");
        assert!((settings.camera_elevation - FRAC_PI_4).abs() < TOLERANCE);
        assert_eq!(settings.sprite_directions, 4);
    }

    #[test]
    fn the_file_may_name_its_struct_and_hold_comments() {
        let parsed = parse_ok(
            "// The game's settings.\nProjectSettings(\n    sprite_directions: 4, // Fewer images.\n)",
        );
        assert_eq!(parsed.file.sprite_directions, 4);
    }

    #[test]
    fn a_misspelled_setting_is_refused_with_its_line() {
        let message = syntax_problem_at(
            "(\n    camera_elevation_deg: 30.0,\n    camera_yaw_dg: 45.0,\n)",
            3,
        );
        assert!(message.contains("`camera_yaw_dg`"), "{message}");
        assert!(message.contains("`camera_yaw_deg`"), "{message}");
    }

    #[test]
    fn a_value_of_the_wrong_type_is_refused_with_its_line() {
        syntax_problem_at("(\n    sprite_directions: \"eight\",\n)", 2);
        syntax_problem_at("(\n    sprite_directions: -8,\n)", 2);
    }

    #[test]
    fn a_setting_given_twice_is_refused() {
        syntax_problem_at("(sprite_directions: 8, sprite_directions: 4)", 1);
    }

    #[test]
    fn text_that_is_not_ron_is_refused() {
        assert!(matches!(parse(""), Err(SettingsProblem::Syntax { .. })));
        assert!(matches!(
            parse("(sprite_directions: 8"),
            Err(SettingsProblem::Syntax { .. })
        ));
    }

    #[test]
    fn elevations_from_side_view_to_top_down_are_accepted() {
        for elevation in ["0.0", "35.264", "90.0"] {
            settings_of(&format!("(camera_elevation_deg: {elevation})"))
                .expect("the elevation is in range");
        }
    }

    #[test]
    fn values_out_of_range_are_refused_naming_the_setting() {
        use Setting::{CameraElevation, CameraYaw, PixelsPerMeter, SpriteDirections};
        assert_out_of_range("(camera_elevation_deg: -1.0)", CameraElevation);
        assert_out_of_range("(camera_elevation_deg: 91.0)", CameraElevation);
        assert_out_of_range("(camera_elevation_deg: NaN)", CameraElevation);
        assert_out_of_range("(camera_yaw_deg: inf)", CameraYaw);
        assert_out_of_range("(sprite_directions: 0)", SpriteDirections);
        assert_out_of_range("(pixels_per_meter: 0.0)", PixelsPerMeter);
        assert_out_of_range("(pixels_per_meter: -64.0)", PixelsPerMeter);
    }

    #[test]
    fn each_setting_out_of_range_is_named_alone() {
        let file = ProjectFile {
            camera_elevation_deg: 120.0,
            sprite_directions: 0,
            ..ProjectFile::default()
        };
        let refused: Vec<_> = Setting::ALL
            .into_iter()
            .filter(|&setting| file.problem(setting).is_some())
            .collect();
        assert_eq!(
            refused,
            [Setting::CameraElevation, Setting::SpriteDirections]
        );
    }

    #[test]
    fn problems_read_as_sentences() {
        let file = ProjectFile {
            camera_elevation_deg: 120.0,
            ..ProjectFile::default()
        };
        let problem = file
            .problem(Setting::CameraElevation)
            .expect("120 is out of range");
        assert_eq!(
            problem.to_string(),
            "`camera_elevation_deg` is 120.0, expected between 0 and 90"
        );
    }

    #[test]
    fn a_file_is_written_as_by_hand_keeping_its_heading() {
        let file = parse_ok(HAND_WRITTEN).file;
        let heading = settings_file::heading(HAND_WRITTEN);
        assert_eq!(format!("{heading}{}", file.body()), HAND_WRITTEN);
    }

    #[test]
    fn a_written_file_reads_back_the_same_settings() {
        let file = ProjectFile {
            camera_elevation_deg: 35.264_39,
            camera_yaw_deg: 0.1,
            sprite_directions: 16,
            pixels_per_meter: 100.0,
        };
        let parsed = parse_ok(&file.body());
        assert!(parsed.defaulted.is_empty(), "{:?}", parsed.defaulted);
        assert_eq!(parsed.file, file);
    }
}
