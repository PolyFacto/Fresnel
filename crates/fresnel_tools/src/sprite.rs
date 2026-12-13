//! A rendered sprite: the frames of each layer, direction and animation, and the description file next to them.
//! This is the contract with the packer, whatever tool rendered the frames (docs/asset-pipeline.md, ADR 0037).

use std::fmt::{self, Display};
use std::fs;
use std::path::{Path, PathBuf};

use fresnel_assets::{PackedSprite, ShadowCasting, SpriteLayer};
use ron::extensions::Extensions;
use serde::Deserialize;

use crate::error::Error;
use crate::mipmap::Alpha;

/// Name of the description file, at the root of a sprite's directory: rendered, or packed.
pub(crate) const DESCRIPTION_FILE: &str = PackedSprite::DESCRIPTION_FILE;

/// The description of a rendered sprite, read from its [`DESCRIPTION_FILE`].
///
/// Each frame of each layer is a PNG file at [`FrameId::path`], all of them [`RenderedSprite::size_px`] wide and
/// high, [`RenderedSprite::supersampling`] times larger than packed.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct RenderedSprite {
    /// Width and height of every frame, in pixels: multiples of `supersampling`.
    pub(crate) size_px: (u32, u32),
    /// Where the anchor, the model's foot on the ground, lies in every frame: in pixels from the top left corner,
    /// at the corner between pixels; multiples of `supersampling`.
    pub(crate) anchor_px: (u32, u32),
    /// Rendered pixels of a packed pixel, along each side: a power of two. The packer averages them into one,
    /// which smooths the edges inside the model (ADR 0049). 1, frames rendered at their packed size, if left
    /// out.
    #[serde(default = "RenderedSprite::no_supersampling")]
    pub(crate) supersampling: u32,
    /// Depths the depth layer spans, in meters along the camera's view from the anchor's: the layer's 0 is the
    /// first, nearer the camera, its 1 the second.
    pub(crate) depth_range_m: (f32, f32),
    /// Directions the sprite is rendered from, evenly spread: direction `d` faces the compass heading
    /// `d × 360° / directions`, 0 facing +Y.
    pub(crate) directions: u32,
    /// The animations, at least one.
    pub(crate) animations: Vec<RenderedAnimation>,
    /// The model it was rendered from, relative to the game's root (the directory of its project settings), its
    /// names separated by `/`: where its pack settings lie, carried into the packed sprite for the editor. `None`
    /// if the renderer does not say.
    #[serde(default)]
    pub(crate) model: Option<String>,
    /// What its pack settings said casts the model's shadows when it was rendered: the render exported its shadow
    /// mesh and marked what that stands for accordingly, if the model is [static](Self::is_static). Cast by the
    /// object if left out, as before the setting existed (ADR 0073).
    #[serde(default)]
    pub(crate) shadow: ShadowCasting,
    /// Whether it is a decal's texture (ADR 0081): one frame seen from straight above, its albedo's alpha graded.
    /// A sprite if left out.
    #[serde(default)]
    pub(crate) decal: bool,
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

/// One frame of a rendered sprite, in every layer: an animation's frame seen from a direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FrameId<'a> {
    /// The animation's name.
    pub(crate) animation: &'a str,
    /// The direction it is seen from, from 0.
    pub(crate) direction: u32,
    /// The frame, from 0.
    pub(crate) frame: u32,
}

impl FrameId<'_> {
    /// Where the frame's `layer` lies, relative to the rendered sprite's directory:
    /// `<animation>/<layer>/<direction>_<frame>.png`, numbers padded with zeros so files sort in order.
    pub(crate) fn path(self, layer: SpriteLayer) -> PathBuf {
        [
            self.animation,
            layer.name(),
            &format!("{:02}_{:03}.png", self.direction, self.frame),
        ]
        .iter()
        .collect()
    }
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
        // The model's path is written bare (`model: "art/hero.blend"`), not as `Some(…)`.
        let options = ron::Options::default().with_default_extension(Extensions::IMPLICIT_SOME);
        let sprite: Self = options.from_str(text).map_err(|error| {
            format!(
                "line {}, column {}: {}",
                error.span.start.line, error.span.start.col, error.code
            )
        })?;
        if sprite.animations.is_empty() {
            return Err("no animation".to_owned());
        }
        let supersampling = sprite.supersampling;
        if !supersampling.is_power_of_two() {
            return Err(format!(
                "supersampling {supersampling} is not a power of two"
            ));
        }
        let is_whole = |(x, y): (u32, u32)| x % supersampling == 0 && y % supersampling == 0;
        if !is_whole(sprite.size_px) || !is_whole(sprite.anchor_px) {
            return Err(format!(
                "the size {:?} and the anchor {:?} must be whole packed pixels, multiples of the supersampling \
                 {supersampling}",
                sprite.size_px, sprite.anchor_px
            ));
        }
        Ok(sprite)
    }

    /// The supersampling of frames rendered at their packed size.
    fn no_supersampling() -> u32 {
        1
    }

    /// Whether the model has no animation but its one still frame, [`PackedSprite::STATIC_ANIMATION`]: only such
    /// a model casts through a mesh.
    pub(crate) fn is_static(&self) -> bool {
        matches!(self.animations.as_slice(), [animation] if animation.name == PackedSprite::STATIC_ANIMATION)
    }

    /// What its albedo's alpha holds once packed: graded for a decal, sharp for a sprite.
    pub(crate) fn alpha(&self) -> Alpha {
        if self.decal {
            Alpha::Graded
        } else {
            Alpha::Sharp
        }
    }

    /// Width and height of every frame once packed, in pixels.
    pub(crate) fn packed_size_px(&self) -> (u32, u32) {
        let (width, height) = self.size_px;
        (width / self.supersampling, height / self.supersampling)
    }

    /// Where the anchor lies in every frame once packed, in pixels from the top left corner.
    pub(crate) fn packed_anchor_px(&self) -> (u32, u32) {
        let (x, y) = self.anchor_px;
        (x / self.supersampling, y / self.supersampling)
    }

    /// How many times frames are halved to their packed size.
    pub(crate) fn halvings(&self) -> u32 {
        self.supersampling.trailing_zeros()
    }

    /// Every frame the description promises: animation by animation, direction by direction, in order.
    pub(crate) fn frames(&self) -> impl Iterator<Item = FrameId<'_>> {
        self.animations.iter().flat_map(move |animation| {
            (0..self.directions).flat_map(move |direction| {
                (0..animation.frames).map(move |frame| FrameId {
                    animation: &animation.name,
                    direction,
                    frame,
                })
            })
        })
    }

    /// Every frame file the description promises, relative to the sprite's directory, layer by layer.
    fn frame_paths(&self) -> impl Iterator<Item = PathBuf> {
        SpriteLayer::ALL
            .into_iter()
            .flat_map(move |layer| self.frames().map(move |frame| frame.path(layer)))
    }

    /// Checks that the sprite rendered into `directory` holds every frame file its description promises.
    ///
    /// # Errors
    ///
    /// [`Error::MissingFrames`] naming how many are missing and the first one.
    pub(crate) fn check_frames(&self, directory: &Path) -> Result<(), Error> {
        let missing: Vec<_> = self
            .frame_paths()
            .filter(|path| !directory.join(path).is_file())
            .collect();
        match missing.first() {
            None => Ok(()),
            Some(first) => Err(Error::MissingFrames {
                count: missing.len(),
                first: directory.join(first),
            }),
        }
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
            "{width}×{height} px ({}× supersampled), anchor at ({anchor_x}, {anchor_y}), {} directions, depth \
             from {nearest:.2} to {farthest:.2} m; animations:",
            self.supersampling, self.directions
        )?;
        for animation in &self.animations {
            write!(
                f,
                " `{}` ({} frame(s) at {} fps)",
                animation.name, animation.frames, animation.frames_per_second
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TemporaryDirectory;

    /// A description as the render script writes it.
    const DESCRIPTION: &str = r#"// Rendered from `hero.blend` by Fresnel's Blender render script.
RenderedSprite(
    size_px: (472, 472),
    anchor_px: (236, 236),
    supersampling: 2,
    depth_range_m: (-1.8244137399393638, 1.8244137399393638),
    directions: 2,
    model: "art/hero.blend",
    shadow: screen_space,
    animations: [
        (name: "idle", frames: 3, frames_per_second: 24.0),
        (name: "walk", frames: 2, frames_per_second: 12.0),
    ],
)
"#;

    fn description() -> RenderedSprite {
        RenderedSprite::parse(DESCRIPTION).expect("the description is valid")
    }

    #[test]
    fn the_render_scripts_description_is_read() {
        let sprite = description();
        assert_eq!(sprite.size_px, (472, 472));
        assert_eq!(sprite.anchor_px, (236, 236));
        assert_eq!(sprite.packed_size_px(), (236, 236));
        assert_eq!(sprite.packed_anchor_px(), (118, 118));
        assert_eq!(sprite.halvings(), 1);
        assert_eq!(sprite.directions, 2);
        assert_eq!(sprite.model.as_deref(), Some("art/hero.blend"));
        assert_eq!(sprite.shadow, ShadowCasting::ScreenSpace);
        assert!(!sprite.is_static());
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
    fn a_sprite_rendered_before_the_shadow_setting_was_cast_by_its_object() {
        let text = DESCRIPTION.replace("    shadow: screen_space,\n", "");
        let sprite = RenderedSprite::parse(&text).expect("the setting may be left out");
        assert_eq!(sprite.shadow, ShadowCasting::Object);
    }

    #[test]
    fn only_a_sprite_of_one_still_animation_is_static() {
        let still = r#"(name: "static", frames: 1, frames_per_second: 24.0)"#;
        let text = DESCRIPTION.replace(
            r#"(name: "idle", frames: 3, frames_per_second: 24.0),"#,
            &format!("{still},"),
        );
        assert!(!RenderedSprite::parse(&text).expect("valid").is_static());
        let text = text.replace(r#"(name: "walk", frames: 2, frames_per_second: 12.0),"#, "");
        assert!(RenderedSprite::parse(&text).expect("valid").is_static());
    }

    #[test]
    fn an_unknown_field_is_refused_with_its_place() {
        let text = DESCRIPTION.replace("directions: 2", "directons: 2");
        let problem = RenderedSprite::parse(&text).expect_err("the field is misspelled");
        assert!(problem.starts_with("line 7, column "), "{problem}");
        assert!(problem.contains("directons"), "{problem}");
    }

    #[test]
    fn frames_without_supersampling_are_packed_as_they_are() {
        let text = DESCRIPTION.replace("    supersampling: 2,\n", "");
        let sprite = RenderedSprite::parse(&text).expect("the supersampling may be left out");
        assert_eq!((sprite.supersampling, sprite.halvings()), (1, 0));
        assert_eq!(sprite.packed_size_px(), sprite.size_px);
    }

    #[test]
    fn supersampling_must_halve_into_whole_packed_pixels() {
        let text = DESCRIPTION.replace("supersampling: 2", "supersampling: 3");
        assert_eq!(
            RenderedSprite::parse(&text),
            Err("supersampling 3 is not a power of two".to_owned())
        );
        let text = DESCRIPTION.replace("supersampling: 2", "supersampling: 16");
        let problem = RenderedSprite::parse(&text).expect_err("472 is not a multiple of 16");
        assert!(
            problem.contains("multiples of the supersampling 16"),
            "{problem}"
        );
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

    fn frame(animation: &str, direction: u32, frame: u32) -> FrameId<'_> {
        FrameId {
            animation,
            direction,
            frame,
        }
    }

    #[test]
    fn frame_paths_name_the_animation_layer_direction_and_frame() {
        assert_eq!(
            frame("walk", 3, 12).path(SpriteLayer::Normal),
            Path::new("walk").join("normal").join("03_012.png")
        );
    }

    #[test]
    fn frames_go_animation_by_animation_then_direction_by_direction() {
        let sprite = description();
        let frames: Vec<_> = sprite.frames().collect();
        // (3 idle + 2 walk frames) × 2 directions.
        assert_eq!(frames.len(), 10);
        assert_eq!(
            frames[..4],
            [
                frame("idle", 0, 0),
                frame("idle", 0, 1),
                frame("idle", 0, 2),
                frame("idle", 1, 0)
            ]
        );
        assert_eq!(frames[9], frame("walk", 1, 1));
    }

    #[test]
    fn every_frame_of_every_layer_is_promised() {
        let paths: Vec<_> = description().frame_paths().collect();
        assert_eq!(paths.len(), 10 * SpriteLayer::ALL.len());
        assert!(paths.contains(&frame("idle", 1, 2).path(SpriteLayer::Emission)));
        assert!(!paths.contains(&frame("walk", 0, 2).path(SpriteLayer::Albedo)));
    }

    #[test]
    fn missing_frames_are_counted_and_the_first_named() {
        let sprite = description();
        let directory = TemporaryDirectory::new("missing_frames");
        let absent = [
            frame("idle", 1, 0).path(SpriteLayer::Depth),
            frame("walk", 0, 1).path(SpriteLayer::Orm),
        ];
        for path in sprite.frame_paths().filter(|path| !absent.contains(path)) {
            directory.write(&path, &[]);
        }
        match sprite.check_frames(directory.path()) {
            Err(Error::MissingFrames { count, first }) => {
                assert_eq!(count, 2);
                assert_eq!(first, directory.path().join(&absent[0]));
            }
            other => panic!("two frames are missing, got {other:?}"),
        }
        directory.write(&absent[0], &[]);
        directory.write(&absent[1], &[]);
        assert!(sprite.check_frames(directory.path()).is_ok());
    }
}
