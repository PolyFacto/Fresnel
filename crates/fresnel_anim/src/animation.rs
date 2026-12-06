//! The animation asset: frames of a sprite sheet and of its depth sheet, their timing and their
//! directions, read from an animation file by the [`AnimationLoader`].

use std::f32::consts::TAU;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fresnel_assets::{Asset, AssetLoader};
use fresnel_math::Vec2;
use fresnel_render::Region;
use serde::Deserialize;

/// The extension of the animation files, without the dot.
pub const ANIMATION_EXTENSION: &str = "anim";

/// The number of directions of an animation whose file does not give it: one, the same frames
/// whatever the direction the entity faces.
const DEFAULT_DIRECTIONS: u32 = 1;

/// Milliseconds per second, to read the duration of a frame.
const MS_PER_S: f64 = 1000.0;

/// What an animation does once its last frame is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum PlayMode {
    /// Starts again from its first frame, such as a walk. The default.
    #[default]
    Loop,
    /// Stays on its last frame, such as a jump or a death: the animation is then finished.
    Once,
}

/// A sprite animation: a sequence of frames of a sprite sheet, each shown for the same time,
/// for one or several directions.
///
/// The sheet is a grid of cells of [`frame_size`](Self::frame_size) pixels, from its top left
/// corner: one row per direction, one column per frame. Row `k` of `n` directions faces the
/// direction of the ground plane `k × 360° / n` from `+x` towards `+y`. Row 0 faces `+x`, down
/// and to the right on the screen, and the rows turn clockwise as seen on the screen: with 8
/// directions, down-right, down, down-left, left, up-left, up, up-right, right. With 4
/// directions, the rows face the 4 directions of the grid.
///
/// An animation can have a [`depth_sheet`](Self::depth_sheet): the
/// [`DepthMap`](fresnel_assets::DepthMap)s of its frames, laid out as its sheet, of the same size.
///
/// An animation is read from an animation file by the [`AnimationLoader`], and played on a
/// sprite by an [`Animator`](crate::Animator).
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    sheet: PathBuf,
    depth_sheet: Option<PathBuf>,
    frame_size: (u32, u32),
    directions: u32,
    frames: u32,
    frame_duration: Duration,
    mode: PlayMode,
}

impl Asset for Animation {}

impl Animation {
    /// The path of the sprite sheet, relative to the root folder of the assets, as given to
    /// [`Assets::load`](fresnel_assets::Assets::load).
    #[must_use]
    pub fn sheet(&self) -> &Path {
        &self.sheet
    }

    /// The path of the depth sheet, relative to the root folder of the assets, or `None` for an
    /// animation without one. The depth sheet holds the depth map of each frame, at the same place
    /// as the frame in the sheet, and is the size of the sheet.
    #[must_use]
    pub fn depth_sheet(&self) -> Option<&Path> {
        self.depth_sheet.as_deref()
    }

    /// The size of one frame, a cell of the sheet, in pixels.
    #[must_use]
    pub fn frame_size(&self) -> (u32, u32) {
        self.frame_size
    }

    /// The number of directions, the rows of the sheet, at least one.
    #[must_use]
    pub fn directions(&self) -> u32 {
        self.directions
    }

    /// The number of frames of each direction, the columns of the sheet, at least one.
    #[must_use]
    pub fn frames(&self) -> u32 {
        self.frames
    }

    /// How long each frame is shown, greater than zero.
    #[must_use]
    pub fn frame_duration(&self) -> Duration {
        self.frame_duration
    }

    /// What the animation does once its last frame is shown.
    #[must_use]
    pub fn mode(&self) -> PlayMode {
        self.mode
    }

    /// How long the animation lasts, from the start of its first frame to the end of its last
    /// one.
    #[must_use]
    pub fn duration(&self) -> Duration {
        self.frame_duration * self.frames
    }

    /// The frame shown `time` after the start of the animation.
    ///
    /// A looping animation starts again from its first frame once it lasted its
    /// [`duration`](Self::duration); an animation played once stays on its last frame.
    #[must_use]
    pub fn frame_at(&self, time: Duration) -> u32 {
        let elapsed = time.as_nanos() / self.frame_duration.as_nanos();
        let frames = u128::from(self.frames);
        let frame = match self.mode {
            PlayMode::Loop => elapsed % frames,
            PlayMode::Once => elapsed.min(frames - 1),
        };
        // Below the number of frames, a `u32`, either way.
        u32::try_from(frame).unwrap_or(self.frames - 1)
    }

    /// The region of the sheet that holds the frame `frame` of the direction `direction`.
    ///
    /// # Panics
    ///
    /// Panics if `frame` or `direction` is not below the number of frames or of directions.
    #[must_use]
    pub fn region(&self, frame: u32, direction: u32) -> Region {
        assert!(
            frame < self.frames && direction < self.directions,
            "the animation has {} frames and {} directions, not a frame {frame} of the direction \
             {direction}",
            self.frames,
            self.directions
        );
        let (width, height) = self.frame_size;
        // The loader checked that the whole grid fits in a `u32`.
        Region::new(frame * width, direction * height, width, height)
    }

    /// The direction whose row of the sheet is the closest to `facing`, a direction of the
    /// ground plane, in world units: `+x` and `+y`.
    ///
    /// Returns `None` when `facing` is zero or not finite, which gives no direction.
    #[must_use]
    pub fn direction_of(&self, facing: Vec2) -> Option<u32> {
        if !facing.is_finite() || facing == Vec2::ZERO {
            return None;
        }
        let directions = u32_to_f32(self.directions);
        let step = TAU / directions;
        // A whole number of steps from `+x`, in `[0, directions)` once wrapped around.
        let sector = (facing.y.atan2(facing.x) / step)
            .round()
            .rem_euclid(directions);
        Some(f32_to_u32(sector).min(self.directions - 1))
    }
}

/// A number of directions, as an `f32`.
#[expect(
    clippy::cast_precision_loss,
    reason = "a sheet holds far fewer than 2^24 directions, the integers `f32` holds exactly"
)]
fn u32_to_f32(value: u32) -> f32 {
    value as f32
}

/// A whole number of directions, from `0.0` to the number of directions, as a `u32`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is a whole number between zero and a number of directions, a `u32`"
)]
fn f32_to_u32(value: f32) -> u32 {
    value as u32
}

/// An animation file, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationFile {
    sheet: PathBuf,
    #[serde(default)]
    depth_sheet: Option<PathBuf>,
    frame_size: (u32, u32),
    #[serde(default = "default_directions")]
    directions: u32,
    frames: u32,
    frame_duration_ms: f64,
    #[serde(default)]
    mode: PlayMode,
}

fn default_directions() -> u32 {
    DEFAULT_DIRECTIONS
}

impl TryFrom<AnimationFile> for Animation {
    type Error = AnimationError;

    fn try_from(file: AnimationFile) -> Result<Self, AnimationError> {
        let (width, height) = file.frame_size;
        if width == 0 || height == 0 {
            return Err(AnimationError::EmptyFrame);
        }
        if file.directions == 0 {
            return Err(AnimationError::NoDirection);
        }
        if file.frames == 0 {
            return Err(AnimationError::NoFrame);
        }
        if width.checked_mul(file.frames).is_none() || height.checked_mul(file.directions).is_none()
        {
            return Err(AnimationError::SheetTooLarge);
        }
        let frame_duration = Duration::try_from_secs_f64(file.frame_duration_ms / MS_PER_S)
            .ok()
            .filter(|duration| !duration.is_zero())
            .ok_or(AnimationError::InvalidDuration(file.frame_duration_ms))?;
        if frame_duration.checked_mul(file.frames).is_none() {
            return Err(AnimationError::TooLong);
        }
        Ok(Self {
            sheet: file.sheet,
            depth_sheet: file.depth_sheet,
            frame_size: file.frame_size,
            directions: file.directions,
            frames: file.frames,
            frame_duration,
            mode: file.mode,
        })
    }
}

/// Why an animation file is not a valid animation.
#[derive(Debug)]
#[non_exhaustive]
pub enum AnimationError {
    /// The file is not valid UTF-8 RON, or does not have the fields of an animation.
    Syntax(ron::error::SpannedError),
    /// The width or the height of the frames is zero.
    EmptyFrame,
    /// The number of directions is zero.
    NoDirection,
    /// The number of frames is zero.
    NoFrame,
    /// The grid of the frames is wider or higher than 2^32 pixels.
    SheetTooLarge,
    /// The duration of a frame, in milliseconds, is not a positive number of nanoseconds at
    /// least.
    InvalidDuration(f64),
    /// The animation lasts longer than a [`Duration`] holds, about 584 billion years.
    TooLong,
}

impl fmt::Display for AnimationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "the file is not an animation: {error}"),
            Self::EmptyFrame => f.write_str("the frames have no pixel: `frame_size` holds a zero"),
            Self::NoDirection => f.write_str("the animation has no direction: `directions` is 0"),
            Self::NoFrame => f.write_str("the animation has no frame: `frames` is 0"),
            Self::SheetTooLarge => f.write_str("the grid of the frames is larger than 2^32 pixels"),
            Self::InvalidDuration(ms) => write!(
                f,
                "`frame_duration_ms` is {ms}: a frame lasts a positive number of milliseconds"
            ),
            Self::TooLong => f.write_str("the animation lasts longer than a `Duration` holds"),
        }
    }
}

impl std::error::Error for AnimationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Syntax(error) => Some(error),
            Self::EmptyFrame
            | Self::NoDirection
            | Self::NoFrame
            | Self::SheetTooLarge
            | Self::InvalidDuration(_)
            | Self::TooLong => None,
        }
    }
}

/// Reads the [`Animation`] of an animation file, of extension [`ANIMATION_EXTENSION`], written
/// in RON.
///
/// Registered by the engine; a game that uses `fresnel_assets` on its own registers it with
/// [`Assets::register_loader`](fresnel_assets::Assets::register_loader).
#[derive(Clone, Copy, Debug, Default)]
pub struct AnimationLoader;

impl AssetLoader for AnimationLoader {
    type Asset = Animation;
    type Error = AnimationError;

    fn extensions(&self) -> &[&str] {
        &[ANIMATION_EXTENSION]
    }

    fn load(&self, bytes: &[u8]) -> Result<Animation, AnimationError> {
        let file: AnimationFile = ron::de::from_bytes(bytes).map_err(AnimationError::Syntax)?;
        Animation::try_from(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Animation, AnimationError> {
        AnimationLoader.load(text.as_bytes())
    }

    /// An animation of `frames` frames of 100 ms, of 10×20 pixels, for `directions` directions.
    fn animation(frames: u32, directions: u32, mode: PlayMode) -> Animation {
        Animation {
            sheet: PathBuf::from("sheet.png"),
            depth_sheet: None,
            frame_size: (10, 20),
            directions,
            frames,
            frame_duration: Duration::from_millis(100),
            mode,
        }
    }

    #[test]
    fn file_gives_every_field() {
        let animation = parse(
            r#"(
                sheet: "hero/walk.png",
                depth_sheet: Some("hero/walk_depth.png"),
                frame_size: (128, 192),
                directions: 8,
                frames: 12,
                frame_duration_ms: 80,
                mode: Once,
            )"#,
        )
        .unwrap();
        assert_eq!(animation.sheet(), Path::new("hero/walk.png"));
        assert_eq!(
            animation.depth_sheet(),
            Some(Path::new("hero/walk_depth.png"))
        );
        assert_eq!(animation.frame_size(), (128, 192));
        assert_eq!(animation.directions(), 8);
        assert_eq!(animation.frames(), 12);
        assert_eq!(animation.frame_duration(), Duration::from_millis(80));
        assert_eq!(animation.mode(), PlayMode::Once);
        assert_eq!(animation.duration(), Duration::from_millis(960));
    }

    #[test]
    fn file_defaults_to_one_direction_looping_without_depth_sheet() {
        let animation = parse(
            r#"(sheet: "torch.png", frame_size: (32, 64), frames: 4, frame_duration_ms: 41.5)"#,
        )
        .unwrap();
        assert_eq!(animation.depth_sheet(), None);
        assert_eq!(animation.directions(), 1);
        assert_eq!(animation.mode(), PlayMode::Loop);
        assert_eq!(animation.frame_duration(), Duration::from_micros(41_500));
    }

    #[test]
    fn invalid_files_are_rejected() {
        let file = |frame_size: &str, directions: u32, frames: u32, duration: &str| {
            parse(&format!(
                r#"(sheet: "a.png", frame_size: {frame_size}, directions: {directions},
                    frames: {frames}, frame_duration_ms: {duration})"#
            ))
        };
        assert!(matches!(
            file("(0, 4)", 1, 1, "10"),
            Err(AnimationError::EmptyFrame)
        ));
        assert!(matches!(
            file("(4, 4)", 0, 1, "10"),
            Err(AnimationError::NoDirection)
        ));
        assert!(matches!(
            file("(4, 4)", 1, 0, "10"),
            Err(AnimationError::NoFrame)
        ));
        assert!(matches!(
            file("(65536, 4)", 1, 65536, "10"),
            Err(AnimationError::SheetTooLarge)
        ));
        for duration in ["0", "-5", "0.0000001", "inf", "NaN"] {
            assert!(
                matches!(
                    file("(4, 4)", 1, 1, duration),
                    Err(AnimationError::InvalidDuration(_))
                ),
                "{duration}"
            );
        }
        assert!(matches!(
            file("(1, 1)", 1, 2000, "1e19"),
            Err(AnimationError::TooLong)
        ));
        assert!(matches!(
            parse(r#"(sheet: "a.png", frames: 1)"#),
            Err(AnimationError::Syntax(_))
        ));
        assert!(matches!(
            parse(
                r#"(sheet: "a.png", frame_size: (4, 4), frames: 1, frame_duration_ms: 10,
                    speed: 2)"#
            ),
            Err(AnimationError::Syntax(_))
        ));
        assert!(matches!(
            AnimationLoader.load(&[0xFF, 0xFE]),
            Err(AnimationError::Syntax(_))
        ));
    }

    #[test]
    fn looping_animation_starts_again_after_its_last_frame() {
        let animation = animation(4, 1, PlayMode::Loop);
        let frame_at = |ms| animation.frame_at(Duration::from_millis(ms));
        assert_eq!(frame_at(0), 0);
        assert_eq!(frame_at(99), 0);
        assert_eq!(frame_at(100), 1);
        assert_eq!(frame_at(399), 3);
        assert_eq!(frame_at(400), 0);
        assert_eq!(frame_at(1_250), 0);
        assert_eq!(frame_at(1_350), 1);
    }

    #[test]
    fn animation_played_once_stays_on_its_last_frame() {
        let animation = animation(4, 1, PlayMode::Once);
        let frame_at = |ms| animation.frame_at(Duration::from_millis(ms));
        assert_eq!(frame_at(250), 2);
        assert_eq!(frame_at(399), 3);
        assert_eq!(frame_at(400), 3);
        assert_eq!(frame_at(1_000_000), 3);
    }

    #[test]
    fn region_is_the_cell_of_the_frame_and_the_direction() {
        let animation = animation(4, 8, PlayMode::Loop);
        assert_eq!(animation.region(0, 0), Region::new(0, 0, 10, 20));
        assert_eq!(animation.region(3, 0), Region::new(30, 0, 10, 20));
        assert_eq!(animation.region(2, 5), Region::new(20, 100, 10, 20));
    }

    #[test]
    #[should_panic(expected = "not a frame 4")]
    fn region_of_a_missing_frame_panics() {
        let _ = animation(4, 1, PlayMode::Loop).region(4, 0);
    }

    #[test]
    fn eight_directions_turn_clockwise_on_the_screen_from_down_right() {
        let animation = animation(1, 8, PlayMode::Loop);
        let direction = |x, y| animation.direction_of(Vec2::new(x, y));
        // +x is down-right on the screen, +y down-left.
        assert_eq!(direction(1.0, 0.0), Some(0));
        assert_eq!(direction(1.0, 1.0), Some(1));
        assert_eq!(direction(0.0, 1.0), Some(2));
        assert_eq!(direction(-1.0, 1.0), Some(3));
        assert_eq!(direction(-1.0, 0.0), Some(4));
        assert_eq!(direction(-1.0, -1.0), Some(5));
        assert_eq!(direction(0.0, -1.0), Some(6));
        assert_eq!(direction(1.0, -1.0), Some(7));
        // The closest row: 20° from +x is still row 0, 25° is row 1.
        let at = |degrees: f32| {
            let radians = degrees.to_radians();
            direction(radians.cos(), radians.sin())
        };
        assert_eq!(at(20.0), Some(0));
        assert_eq!(at(25.0), Some(1));
        assert_eq!(at(-20.0), Some(0));
        assert_eq!(at(-25.0), Some(7));
        assert_eq!(at(179.0), Some(4));
        assert_eq!(at(-179.0), Some(4));
    }

    #[test]
    fn four_directions_face_the_grid() {
        let animation = animation(1, 4, PlayMode::Loop);
        let direction = |x, y| animation.direction_of(Vec2::new(x, y));
        assert_eq!(direction(3.0, 0.5), Some(0));
        assert_eq!(direction(0.2, 2.0), Some(1));
        assert_eq!(direction(-1.0, 0.0), Some(2));
        assert_eq!(direction(0.0, -0.5), Some(3));
    }

    #[test]
    fn one_direction_faces_everywhere() {
        let animation = animation(1, 1, PlayMode::Loop);
        for (x, y) in [(1.0, 0.0), (-1.0, 0.01), (0.0, -3.0), (-1.0, -0.01)] {
            assert_eq!(animation.direction_of(Vec2::new(x, y)), Some(0));
        }
    }

    #[test]
    fn zero_or_invalid_facing_gives_no_direction() {
        let animation = animation(1, 8, PlayMode::Loop);
        for facing in [
            Vec2::ZERO,
            Vec2::new(f32::NAN, 1.0),
            Vec2::new(f32::INFINITY, 0.0),
        ] {
            assert_eq!(animation.direction_of(facing), None);
        }
    }
}
