//! Project settings read from real files.

use fresnel_assets::{Error, ProjectSettings, SettingsProblem};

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
    assert!(
        matches!(error, Error::ReadProjectSettings { .. }),
        "{error}"
    );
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
