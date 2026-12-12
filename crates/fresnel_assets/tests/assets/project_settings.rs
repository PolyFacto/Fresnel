//! Project settings read from real files.

use std::fs;

use fresnel_assets::{
    Error, FileSetting, ProjectFile, ProjectSettings, Setting, SettingsFile, SettingsProblem,
};

use crate::common::Content;

/// Name of the project settings file in a game's repository.
const FILE: &str = "project.ron";

#[test]
fn settings_are_read_from_the_file() {
    let game = Content::new("project_settings_read", "game");
    game.file(FILE, "(sprite_directions: 4, pixels_per_meter: 128.0)");
    let settings = ProjectSettings::load(game.root.join(FILE)).expect("the file is valid");
    assert_eq!(settings.sprite_directions, 4);
    assert!((settings.pixels_per_meter - 128.0).abs() < f32::EPSILON);
    assert_eq!(
        settings.camera_elevation,
        ProjectSettings::default().camera_elevation
    );
}

#[test]
fn a_missing_file_is_an_error_naming_it() {
    let game = Content::new("project_settings_missing", "game");
    let error = ProjectSettings::load(game.root.join(FILE)).expect_err("no file was written");
    assert!(matches!(error, Error::ReadSettings { .. }), "{error}");
    assert!(error.to_string().contains(FILE), "{error}");
}

#[test]
fn an_invalid_file_is_an_error_naming_it_and_the_line() {
    let game = Content::new("project_settings_invalid", "game");
    game.file(
        FILE,
        "(\n    camera_elevation_deg: 30.0,\n    yaw: 45.0,\n)",
    );
    let error = ProjectSettings::load(game.root.join(FILE)).expect_err("`yaw` is not a setting");
    let message = error.to_string();
    assert!(
        matches!(
            error,
            Error::InvalidProjectSettings {
                problem: SettingsProblem::Syntax { line: 3, .. },
                ..
            }
        ),
        "{message}"
    );
    assert!(
        message.contains(FILE) && message.contains("yaw"),
        "{message}"
    );
}

#[test]
fn saved_settings_load_back_and_keep_the_heading_comments() {
    let game = Content::new("project_settings_saved", "game");
    game.file(
        FILE,
        "// How the kit is rendered.\n(sprite_directions: 4)\n",
    );
    let path = game.root.join(FILE);
    let mut file = ProjectFile::read(&path).expect("the file is valid");
    file.camera_elevation_deg = 35.0;
    file.save(&path).expect("the settings are valid");

    let text = fs::read_to_string(&path).expect("the file was written");
    assert!(
        text.starts_with("// How the kit is rendered.\nProjectSettings(\n"),
        "{text}"
    );
    assert!(text.contains(Setting::CameraElevation.meaning()), "{text}");
    assert_eq!(
        ProjectFile::read(&path).expect("the saved file is valid"),
        file
    );
    let settings = ProjectSettings::load(&path).expect("the saved file is valid");
    assert_eq!(settings.sprite_directions, 4);
    assert!((settings.camera_elevation - 35.0_f32.to_radians()).abs() < f32::EPSILON);
}

#[test]
fn settings_out_of_range_are_not_saved() {
    let game = Content::new("project_settings_not_saved", "game");
    let original = "(sprite_directions: 4)";
    game.file(FILE, original);
    let path = game.root.join(FILE);
    let file = ProjectFile {
        pixels_per_meter: 0.0,
        ..ProjectFile::default()
    };
    let error = file.save(&path).expect_err("0 pixels per meter is refused");
    assert!(
        matches!(
            error,
            Error::InvalidProjectSettings {
                problem: SettingsProblem::OutOfRange {
                    setting: Setting::PixelsPerMeter,
                    ..
                },
                ..
            }
        ),
        "{error}"
    );
    assert_eq!(
        fs::read_to_string(&path).expect("the file is there"),
        original
    );
}
