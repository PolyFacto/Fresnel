//! Pack settings read from real files, next to a model.

use std::fs;
use std::path::Path;

use fresnel_assets::{
    Error, PackSetting, PackSettings, SettingsFile, SettingsProblem, SpriteLayer,
};

use crate::common::Content;

/// The model whose pack settings the tests read, relative to the game's root.
const MODEL: &str = "art/sign.blend";

#[test]
fn a_model_without_settings_takes_the_defaults() {
    let game = Content::new("pack_settings_none", "game");
    let path = PackSettings::path_of(&game.root.join(MODEL));
    assert_eq!(
        PackSettings::load(&path).ok(),
        Some(PackSettings::default())
    );
}

#[test]
fn settings_are_read_from_the_file_next_to_the_model() {
    let game = Content::new("pack_settings_read", "game");
    game.file(
        "art/sign.pack.ron",
        "(directions: 1, uncompressed: [albedo])",
    );
    let path = PackSettings::path_of(&game.root.join(MODEL));
    let settings = PackSettings::load(&path).expect("the file is valid");
    assert_eq!(settings.directions, Some(1));
    assert!(settings.is_uncompressed(SpriteLayer::Albedo));
}

#[test]
fn an_invalid_file_is_an_error_naming_it() {
    let game = Content::new("pack_settings_invalid", "game");
    game.file("art/sign.pack.ron", "(\n    mipmaps: 5,\n)");
    let path = PackSettings::path_of(&game.root.join(MODEL));
    let error = PackSettings::load(&path).expect_err("5 mipmaps are refused");
    assert!(
        matches!(
            error,
            Error::InvalidPackSettings {
                problem: SettingsProblem::OutOfRange {
                    setting: PackSetting::Mipmaps,
                    ..
                },
                ..
            }
        ),
        "{error}"
    );
    assert!(error.to_string().contains("sign.pack.ron"), "{error}");
}

#[test]
fn saved_settings_load_back_and_keep_the_heading_comments() {
    let game = Content::new("pack_settings_saved", "game");
    game.file("art/sign.pack.ron", "// Its text is fine.\n()\n");
    let path = PackSettings::path_of(&game.root.join(MODEL));
    let mut settings = PackSettings::read(&path).expect("the file is valid");
    settings.mipmaps = 0;
    settings.set_uncompressed(SpriteLayer::Emission, true);
    settings.save(&path).expect("the settings are valid");

    let text = fs::read_to_string(&path).expect("the file was written");
    assert!(
        text.starts_with("// Its text is fine.\nPackSettings(\n"),
        "{text}"
    );
    assert_eq!(PackSettings::load(&path).ok(), Some(settings));
}

#[test]
fn settings_are_saved_for_a_model_that_had_none() {
    let game = Content::new("pack_settings_new", "game");
    game.directory("art");
    let path = PackSettings::path_of(&game.root.join(Path::new(MODEL)));
    let settings = PackSettings {
        directions: Some(4),
        ..PackSettings::default()
    };
    settings.save(&path).expect("the settings are valid");
    assert_eq!(PackSettings::load(&path).ok(), Some(settings));
}
