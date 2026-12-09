//! A game's project settings: the values the engine and the asset tools must agree on, read from one RON file
//! (ADR 0036).

use std::fmt::{self, Display};
use std::fs;
use std::ops::RangeInclusive;
use std::path::Path;

use fresnel_ecs::Resource;
use ron::extensions::Extensions;
use serde::Deserialize;

use crate::{Error, ron_syntax};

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
const CAMERA_ELEVATION_RANGE_DEG: RangeInclusive<f32> = 0.0..=90.0;

/// A game's project settings: what the engine and the asset tools must agree on, read from the game's
/// `project.ron` (ADR 0036, `docs/asset-pipeline.md#project-settings`).
///
/// It is also a resource of the world, which games insert once loaded: the renderer reads the sprites' pixels per
/// meter from it.
///
/// The file lies at the root of the game's repository, next to its content, not in it: a mod cannot change the
/// angle the game's sprites were rendered at. Angles are written in degrees in the file, and held in radians here,
/// like every angle of the engine.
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
    /// [`Error::ReadProjectSettings`] if the file cannot be read, [`Error::InvalidProjectSettings`] if it is not
    /// valid: not RON, a field the settings do not have (a misspelled one), a value of the wrong type or out of
    /// its range.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        let text = fs::read_to_string(path).map_err(|source| Error::ReadProjectSettings {
            path: path.to_owned(),
            source,
        })?;
        let parsed = parse(&text).map_err(|problem| Error::InvalidProjectSettings {
            path: path.to_owned(),
            problem,
        })?;
        for defaulted in &parsed.defaulted {
            fresnel_core::warn!(
                "project settings `{}`: `{}` missing, using {}",
                path.display(),
                defaulted.name,
                defaulted.value
            );
        }
        Ok(parsed.settings)
    }
}

/// Why a project settings file is not valid.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum SettingsProblem {
    /// The text is not RON, holds a field the settings do not have, or a value of the wrong type.
    Syntax {
        /// Line of the problem, from 1.
        line: usize,
        /// Column of the problem, from 1.
        column: usize,
        /// What is wrong.
        message: String,
    },
    /// A value lies outside what the setting accepts.
    OutOfRange {
        /// The setting, as the file names it.
        setting: &'static str,
        /// The value the file gives.
        value: String,
        /// What the setting accepts.
        expected: &'static str,
    },
}

impl Display for SettingsProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax {
                line,
                column,
                message,
            } => write!(f, "line {line}, column {column}: {message}"),
            Self::OutOfRange {
                setting,
                value,
                expected,
            } => write!(f, "`{setting}` is {value}, expected {expected}"),
        }
    }
}

/// The file as written: every setting may be left out. Named like the settings, so that a file may start with
/// `ProjectSettings(`.
#[derive(Default, Deserialize)]
#[serde(rename = "ProjectSettings", default, deny_unknown_fields)]
struct SettingsFile {
    camera_elevation_deg: Option<f32>,
    camera_yaw_deg: Option<f32>,
    sprite_directions: Option<u32>,
    pixels_per_meter: Option<f32>,
}

/// Settings read from a file, and those it left out.
#[derive(Debug)]
struct Parsed {
    settings: ProjectSettings,
    defaulted: Vec<DefaultedSetting>,
}

/// A setting the file left out, which took its default value.
#[derive(Debug, PartialEq)]
struct DefaultedSetting {
    /// The setting, as the file names it.
    name: &'static str,
    /// Its default value, as the file would write it.
    value: String,
}

/// Reads the settings from the text of a project settings file.
fn parse(text: &str) -> Result<Parsed, SettingsProblem> {
    // Settings are written bare (`pixels_per_meter: 64.0`), not as `Some(64.0)`.
    let options = ron::Options::default().with_default_extension(Extensions::IMPLICIT_SOME);
    let file: SettingsFile = options.from_str(text).map_err(|error| {
        let (line, column, message) = ron_syntax::locate(&error);
        SettingsProblem::Syntax {
            line,
            column,
            message,
        }
    })?;
    let mut defaulted = Vec::new();
    let elevation_deg = or_default(
        file.camera_elevation_deg,
        "camera_elevation_deg",
        DEFAULT_CAMERA_ELEVATION_DEG,
        &mut defaulted,
    );
    let yaw_deg = or_default(
        file.camera_yaw_deg,
        "camera_yaw_deg",
        DEFAULT_CAMERA_YAW_DEG,
        &mut defaulted,
    );
    let sprite_directions = or_default(
        file.sprite_directions,
        "sprite_directions",
        DEFAULT_SPRITE_DIRECTIONS,
        &mut defaulted,
    );
    let pixels_per_meter = or_default(
        file.pixels_per_meter,
        "pixels_per_meter",
        DEFAULT_PIXELS_PER_METER,
        &mut defaulted,
    );

    check(
        "camera_elevation_deg",
        elevation_deg,
        CAMERA_ELEVATION_RANGE_DEG.contains(&elevation_deg),
        "between 0 and 90",
    )?;
    check("camera_yaw_deg", yaw_deg, yaw_deg.is_finite(), "a number")?;
    check(
        "sprite_directions",
        sprite_directions,
        sprite_directions >= 1,
        "at least 1",
    )?;
    check(
        "pixels_per_meter",
        pixels_per_meter,
        pixels_per_meter.is_finite() && pixels_per_meter > 0.0,
        "above 0",
    )?;

    Ok(Parsed {
        settings: ProjectSettings {
            camera_elevation: elevation_deg.to_radians(),
            camera_yaw: yaw_deg.to_radians(),
            sprite_directions,
            pixels_per_meter,
        },
        defaulted,
    })
}

/// The value the file gives for the setting `name`, or else `default`, recorded in `defaulted`.
fn or_default<T: Display>(
    value: Option<T>,
    name: &'static str,
    default: T,
    defaulted: &mut Vec<DefaultedSetting>,
) -> T {
    value.unwrap_or_else(|| {
        defaulted.push(DefaultedSetting {
            name,
            value: default.to_string(),
        });
        default
    })
}

/// Fails with [`SettingsProblem::OutOfRange`] unless `is_valid`.
fn check(
    setting: &'static str,
    value: impl Display,
    is_valid: bool,
    expected: &'static str,
) -> Result<(), SettingsProblem> {
    if is_valid {
        Ok(())
    } else {
        Err(SettingsProblem::OutOfRange {
            setting,
            value: value.to_string(),
            expected,
        })
    }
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

    fn parse_ok(text: &str) -> Parsed {
        parse(text).expect("the test file is valid")
    }

    fn assert_out_of_range(text: &str, expected_setting: &str) {
        match parse(text) {
            Err(SettingsProblem::OutOfRange { setting, .. }) => {
                assert_eq!(setting, expected_setting)
            }
            other => panic!("expected `{expected_setting}` out of range, got {other:?}"),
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
        let settings = parsed.settings;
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
    }

    #[test]
    fn an_empty_file_gives_the_defaults_and_names_each_setting_left_out() {
        let parsed = parse_ok("()");
        assert_eq!(parsed.settings, ProjectSettings::default());
        let names: Vec<_> = parsed
            .defaulted
            .iter()
            .map(|setting| setting.name)
            .collect();
        assert_eq!(
            names,
            [
                "camera_elevation_deg",
                "camera_yaw_deg",
                "sprite_directions",
                "pixels_per_meter"
            ]
        );
    }

    #[test]
    fn a_setting_left_out_takes_its_default_and_the_others_their_value() {
        let parsed = parse_ok("(camera_elevation_deg: 45.0, sprite_directions: 4)");
        assert_eq!(
            parsed.defaulted,
            [
                DefaultedSetting {
                    name: "camera_yaw_deg",
                    value: "45".to_owned()
                },
                DefaultedSetting {
                    name: "pixels_per_meter",
                    value: "64".to_owned()
                },
            ]
        );
        assert!((parsed.settings.camera_elevation - FRAC_PI_4).abs() < TOLERANCE);
        assert_eq!(parsed.settings.sprite_directions, 4);
    }

    #[test]
    fn the_file_may_name_its_struct_and_hold_comments() {
        let parsed = parse_ok(
            "// The game's settings.\nProjectSettings(\n    sprite_directions: 4, // Fewer images.\n)",
        );
        assert_eq!(parsed.settings.sprite_directions, 4);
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
            parse_ok(&format!("(camera_elevation_deg: {elevation})"));
        }
    }

    #[test]
    fn values_out_of_range_are_refused_naming_the_setting() {
        assert_out_of_range("(camera_elevation_deg: -1.0)", "camera_elevation_deg");
        assert_out_of_range("(camera_elevation_deg: 91.0)", "camera_elevation_deg");
        assert_out_of_range("(camera_elevation_deg: NaN)", "camera_elevation_deg");
        assert_out_of_range("(camera_yaw_deg: inf)", "camera_yaw_deg");
        assert_out_of_range("(sprite_directions: 0)", "sprite_directions");
        assert_out_of_range("(pixels_per_meter: 0.0)", "pixels_per_meter");
        assert_out_of_range("(pixels_per_meter: -64.0)", "pixels_per_meter");
    }

    #[test]
    fn problems_read_as_sentences() {
        let problem = SettingsProblem::OutOfRange {
            setting: "camera_elevation_deg",
            value: "120".to_owned(),
            expected: "between 0 and 90",
        };
        assert_eq!(
            problem.to_string(),
            "`camera_elevation_deg` is 120, expected between 0 and 90"
        );
    }
}
