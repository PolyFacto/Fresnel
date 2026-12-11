//! The `render` command: a Blender model rendered into enriched sprite layers, at the angle and scale of the
//! game's project settings, and its collision and shadow mesh exported beside them (docs/asset-pipeline.md).

use std::ffi::OsString;
use std::fs;
use std::path::Path;

use fresnel_assets::ProjectSettings;

use crate::blender::{Blender, Script};
use crate::cli::RenderRequest;
use crate::collision;
use crate::error::Error;
use crate::exported;
use crate::shadow;
use crate::sprite::RenderedSprite;

/// Rendered pixels of a packed pixel, along each side (ADR 0049): the render script gives each rendered pixel one
/// surface, so that the G-buffer's layers never blend two; the packer then averages each square of them into one
/// pixel, which smooths the edges inside the model (a pillar's flutes, the joints of a floor) without blurring
/// its silhouette. Two gives an edge five shades instead of two, at about 2.5 times the render time.
const SUPERSAMPLING: u32 = 2;

/// Renders the model of `request`, then checks that every frame its description promises was written, and writes
/// the model's collision and shadow mesh.
///
/// # Errors
///
/// Any [`Error`] but [`Error::Usage`]: the project settings are invalid, the model or Blender cannot be found,
/// the render fails, its output is incomplete, the model's collision is refused (see [`collision::export`]), or
/// the script's export of its shadow mesh cannot be read (see [`shadow::export`]).
pub(crate) fn run(request: &RenderRequest) -> Result<(), Error> {
    let settings = ProjectSettings::load(&request.project)?;
    // Blender opens its default scene when the file does not exist, and would render that.
    if !request.model.is_file() {
        return Err(Error::ModelNotFound {
            path: request.model.clone(),
        });
    }
    fs::create_dir_all(&request.output).map_err(|source| Error::CreateOutput {
        path: request.output.clone(),
        source,
    })?;
    fresnel_core::info!(
        "rendering `{}` into `{}`, {} directions",
        request.model.display(),
        request.output.display(),
        settings.sprite_directions
    );
    // A former render's exports, left by a failure, must not pass for this one's.
    for source in [collision::SOURCE_FILE, shadow::SOURCE_FILE] {
        exported::remove(&request.output.join(source))?;
    }
    Blender::locate(request.blender.clone()).run(
        Script::RenderSprites,
        Some(&request.model),
        &script_arguments(&settings, &request.output),
    )?;

    let sprite = RenderedSprite::load(&request.output)?;
    sprite.check_frames(&request.output)?;
    fresnel_core::info!("rendered sprite: {sprite}");
    collision::export(&request.output, request.surfaces.as_deref())?;
    shadow::export(&request.output)
}

/// The render script's arguments: where to write the sprite, its collided objects and the objects a mesh casts the
/// shadows of, the project's angle (in radians), directions and scale, and the [`SUPERSAMPLING`].
fn script_arguments(settings: &ProjectSettings, output: &Path) -> Vec<OsString> {
    let options = [
        (
            "--camera-elevation-rad",
            settings.camera_elevation.to_string(),
        ),
        ("--camera-yaw-rad", settings.camera_yaw.to_string()),
        ("--directions", settings.sprite_directions.to_string()),
        ("--pixels-per-meter", settings.pixels_per_meter.to_string()),
        ("--supersampling", SUPERSAMPLING.to_string()),
    ];
    let mut arguments = vec![
        OsString::from("--output"),
        output.into(),
        OsString::from("--collision-source"),
        output.join(collision::SOURCE_FILE).into(),
        OsString::from("--shadow-source"),
        output.join(shadow::SOURCE_FILE).into(),
    ];
    for (name, value) in options {
        arguments.extend([name.into(), value.into()]);
    }
    arguments
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_4, FRAC_PI_6};

    use super::*;

    #[test]
    fn the_script_receives_the_projects_settings() {
        let settings = ProjectSettings {
            camera_elevation: FRAC_PI_6,
            camera_yaw: FRAC_PI_4,
            sprite_directions: 16,
            pixels_per_meter: 48.0,
        };
        let arguments = script_arguments(&settings, Path::new("out/hero"));
        let source = Path::new("out/hero").join(collision::SOURCE_FILE);
        let shadow = Path::new("out/hero").join(shadow::SOURCE_FILE);
        let expected = [
            "--output",
            "out/hero",
            "--collision-source",
            source.to_str().expect("the path is text"),
            "--shadow-source",
            shadow.to_str().expect("the path is text"),
            "--camera-elevation-rad",
            "0.5235988",
            "--camera-yaw-rad",
            "0.7853982",
            "--directions",
            "16",
            "--pixels-per-meter",
            "48",
            "--supersampling",
            "2",
        ];
        assert_eq!(arguments, expected.map(OsString::from));
    }
}
