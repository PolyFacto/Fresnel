//! A rendered sprite: the frames of each layer, direction and animation, and the description file next to them.
//! This is the contract with the packer, whatever tool rendered the frames (docs/asset-pipeline.md, ADR 0037).

use std::fmt::{self, Display};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::Error;

/// Name of the description file, at the root of the rendered sprite's directory.
const DESCRIPTION_FILE: &str = "sprite.ron";

/// The description of a rendered sprite, read from its [`DESCRIPTION_FILE`].
///
/// Each frame of each layer is a PNG file at [`frame_path`], all of them [`RenderedSprite::size_px`] wide and
/// high.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct RenderedSprite {
    /// Width and height of every frame, in pixels.
    pub(crate) size_px: (u32, u32),
    /// Where the anchor, the model's foot on the ground, lies in every frame: in pixels from the top left corner,
    /// at the corner between pixels.
    pub(crate) anchor_px: (u32, u32),
    /// Depths the depth layer spans, in meters along the camera's view from the anchor's: the layer's 0 is the
    /// first, nearer the camera, its 1 the second.
    pub(crate) depth_range_m: (f32, f32),
    /// Directions the sprite is rendered from, evenly spread: direction `d` faces the compass heading
    /// `d × 360° / directions`, 0 facing +Y.
    pub(crate) directions: u32,
    /// The animations, at least one.
    pub(crate) animations: Vec<RenderedAnimation>,
}

/// One animation of a rendered sprite.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct RenderedAnimation {
    /// Its name, which games play it by: lowercase letters, digits, `_` and `-`.
    pub(crate) name: String,
    /// Its frames, numbered from 0.
    pub(crate) frames: u32,
    /// How fast it plays.
    pub(crate) frames_per_second: f32,
}

/// The layers of every frame (docs/asset-pipeline.md): the enriched sprite the engine lights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Layer {
    /// Base color in sRGB and coverage, 8 bits per channel.
    Albedo,
    /// World-space normal, from [-1, 1] to [0, 1], 16 bits per channel.
    Normal,
    /// Depth along the view, across [`RenderedSprite::depth_range_m`], 16 bits.
    Depth,
    /// Ambient occlusion, roughness and metallic, in that order (glTF's), 8 bits per channel.
    Orm,
    /// Emitted color in sRGB, 8 bits per channel.
    Emission,
}

impl Layer {
    /// Every layer, in the order of the documentation.
    pub(crate) const ALL: [Self; 5] = [
        Self::Albedo,
        Self::Normal,
        Self::Depth,
        Self::Orm,
        Self::Emission,
    ];

    /// The layer's name, which is its directory's.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Albedo => "albedo",
            Self::Normal => "normal",
            Self::Depth => "depth",
            Self::Orm => "orm",
            Self::Emission => "emission",
        }
    }
}

/// Where a frame of a layer lies, relative to the rendered sprite's directory:
/// `<animation>/<layer>/<direction>_<frame>.png`, numbers padded with zeros so files sort in order.
pub(crate) fn frame_path(animation: &str, layer: Layer, direction: u32, frame: u32) -> PathBuf {
    [
        animation,
        layer.name(),
        &format!("{direction:02}_{frame:03}.png"),
    ]
    .iter()
    .collect()
}

impl RenderedSprite {
    /// Reads the description of the sprite rendered into `directory`.
    ///
    /// # Errors
    ///
    /// [`Error::ReadDescription`] if the file cannot be read, [`Error::InvalidDescription`] if it is not a valid
    /// description.
    pub(crate) fn load(directory: &Path) -> Result<Self, Error> {
        let path = directory.join(DESCRIPTION_FILE);
        let text = fs::read_to_string(&path).map_err(|source| Error::ReadDescription {
            path: path.clone(),
            source,
        })?;
        Self::parse(&text).map_err(|problem| Error::InvalidDescription { path, problem })
    }

    fn parse(text: &str) -> Result<Self, String> {
        let sprite: Self = ron::from_str(text).map_err(|error| {
            format!(
                "line {}, column {}: {}",
                error.span.start.line, error.span.start.col, error.code
            )
        })?;
        if sprite.animations.is_empty() {
            return Err("no animation".to_owned());
        }
        Ok(sprite)
    }

    /// Every frame file the description promises, relative to the sprite's directory.
    pub(crate) fn frame_paths(&self) -> impl Iterator<Item = PathBuf> {
        self.animations.iter().flat_map(move |animation| {
            Layer::ALL.into_iter().flat_map(move |layer| {
                (0..self.directions).flat_map(move |direction| {
                    (0..animation.frames)
                        .map(move |frame| frame_path(&animation.name, layer, direction, frame))
                })
            })
        })
    }

    /// The frame files the description promises that `directory` does not hold.
    pub(crate) fn missing_frames(&self, directory: &Path) -> Vec<PathBuf> {
        self.frame_paths()
            .filter(|path| !directory.join(path).is_file())
            .collect()
    }
}

impl Display for RenderedSprite {
    /// A summary for the log: size, anchor, directions, depth and animations.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (width, height) = self.size_px;
        let (anchor_x, anchor_y) = self.anchor_px;
        let (nearest, farthest) = self.depth_range_m;
        write!(
            f,
            "{width}×{height} px, anchor at ({anchor_x}, {anchor_y}), {} directions, depth from {nearest:.2} to \
             {farthest:.2} m; animations:",
            self.directions
        )?;
        for animation in &self.animations {
            write!(
                f,
                " `{}` ({} frames at {} fps)",
                animation.name, animation.frames, animation.frames_per_second
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A description as the render script writes it.
    const DESCRIPTION: &str = r#"// Rendered from `hero.blend` by Fresnel's Blender render script.
RenderedSprite(
    size_px: (236, 236),
    anchor_px: (118, 118),
    depth_range_m: (-1.8244137399393638, 1.8244137399393638),
    directions: 2,
    animations: [
        (name: "idle", frames: 3, frames_per_second: 24.0),
        (name: "walk", frames: 2, frames_per_second: 12.0),
    ],
)
"#;

    fn description() -> RenderedSprite {
        RenderedSprite::parse(DESCRIPTION).expect("the description is valid")
    }

    /// A directory of its own under the system's temporary directory, emptied when created.
    fn temporary_directory(test: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("fresnel_tools_{test}_{}", std::process::id()));
        if directory.exists() {
            fs::remove_dir_all(&directory).expect("the previous run's directory can be removed");
        }
        fs::create_dir_all(&directory).expect("the directory can be created");
        directory
    }

    #[test]
    fn the_render_scripts_description_is_read() {
        let sprite = description();
        assert_eq!(sprite.size_px, (236, 236));
        assert_eq!(sprite.anchor_px, (118, 118));
        assert_eq!(sprite.directions, 2);
        assert_eq!(
            sprite.animations[1],
            RenderedAnimation {
                name: "walk".to_owned(),
                frames: 2,
                frames_per_second: 12.0,
            }
        );
    }

    #[test]
    fn an_unknown_field_is_refused_with_its_place() {
        let text = DESCRIPTION.replace("directions: 2", "directons: 2");
        let problem = RenderedSprite::parse(&text).expect_err("the field is misspelled");
        assert!(problem.starts_with("line 6, column "), "{problem}");
        assert!(problem.contains("directons"), "{problem}");
    }

    #[test]
    fn a_sprite_without_animation_is_refused() {
        let text = DESCRIPTION
            .lines()
            .filter(|line| !line.contains("(name:"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(RenderedSprite::parse(&text), Err("no animation".to_owned()));
    }

    #[test]
    fn frame_paths_name_the_animation_layer_direction_and_frame() {
        assert_eq!(
            frame_path("walk", Layer::Normal, 3, 12),
            Path::new("walk").join("normal").join("03_012.png")
        );
    }

    #[test]
    fn every_frame_of_every_layer_direction_and_animation_is_promised() {
        let paths: Vec<_> = description().frame_paths().collect();
        // (3 idle + 2 walk frames) × 2 directions × 5 layers.
        assert_eq!(paths.len(), 50);
        assert!(paths.contains(&frame_path("idle", Layer::Emission, 1, 2)));
        assert!(!paths.contains(&frame_path("walk", Layer::Albedo, 0, 2)));
    }

    #[test]
    fn missing_frames_are_listed() {
        let sprite = description();
        let directory = temporary_directory("missing_frames");
        let absent = frame_path("idle", Layer::Depth, 1, 0);
        for path in sprite.frame_paths().filter(|path| *path != absent) {
            let file = directory.join(path);
            fs::create_dir_all(file.parent().expect("a frame lies in a directory"))
                .expect("the frame's directory can be created");
            fs::write(file, []).expect("the frame can be written");
        }
        assert_eq!(sprite.missing_frames(&directory), [absent]);
        fs::remove_dir_all(directory).expect("the directory can be removed");
    }
}
