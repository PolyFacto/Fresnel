//! Packed sprites loaded from their description: read as RON, then checked, so that whatever draws them can
//! trust every frame it names.

use std::collections::HashSet;
use std::fmt;

use super::{PackedAnimation, PackedFrame, PackedSprite};
use crate::{Asset, ron_syntax};

/// A packed sprite is loaded from its description, `sprite.ron`, as `fresnel_tools pack` writes it. The atlas
/// pages it names, next to it, are loaded by what draws it.
///
/// The description is checked: whatever draws a loaded `PackedSprite` finds every direction of every animation,
/// with the same number of frames, each on a page it has and within it.
impl Asset for PackedSprite {
    type Error = SpriteProblem;

    fn decode(bytes: &[u8]) -> Result<Self, SpriteProblem> {
        let sprite: Self = ron::de::from_bytes(bytes).map_err(|error| {
            let (line, column, message) = ron_syntax::locate(&error);
            SpriteProblem::Syntax {
                line,
                column,
                message,
            }
        })?;
        sprite.check()?;
        Ok(sprite)
    }
}

impl PackedSprite {
    /// Checks that the description is whole and consistent.
    fn check(&self) -> Result<(), SpriteProblem> {
        if self.directions == 0 {
            return Err(SpriteProblem::NoDirection);
        }
        if self.animations.is_empty() {
            return Err(SpriteProblem::NoAnimation);
        }
        if let Some(page) = self
            .page_sizes_px
            .iter()
            .position(|&(width, height)| width == 0 || height == 0)
        {
            return Err(SpriteProblem::EmptyPage { page });
        }
        let mut names = HashSet::new();
        for animation in &self.animations {
            if !names.insert(animation.name.as_str()) {
                return Err(SpriteProblem::DuplicateAnimation {
                    name: animation.name.clone(),
                });
            }
            self.check_animation(animation)?;
        }
        Ok(())
    }

    /// Checks `animation`: its frame rate, its directions, its frames.
    fn check_animation(&self, animation: &PackedAnimation) -> Result<(), SpriteProblem> {
        let name = || animation.name.clone();
        let rate = animation.frames_per_second;
        if !(rate.is_finite() && rate > 0.0) {
            return Err(SpriteProblem::FrameRate {
                animation: name(),
                frames_per_second: rate,
            });
        }
        if animation.frames.len() != self.directions as usize {
            return Err(SpriteProblem::DirectionCount {
                animation: name(),
                found: animation.frames.len(),
                expected: self.directions,
            });
        }
        let expected = animation.frames.first().map_or(0, Vec::len);
        if expected == 0 {
            return Err(SpriteProblem::NoFrame { animation: name() });
        }
        for (direction, frames) in animation.frames.iter().enumerate() {
            if frames.len() != expected {
                return Err(SpriteProblem::FrameCount {
                    animation: name(),
                    direction,
                    found: frames.len(),
                    expected,
                });
            }
            for (frame, packed) in frames.iter().enumerate() {
                self.check_frame(packed).map_err(|problem| {
                    problem.at(FrameLocation {
                        animation: name(),
                        direction,
                        frame,
                    })
                })?;
            }
        }
        Ok(())
    }

    /// Checks that `frame` lies on a page of the sprite, within it.
    fn check_frame(&self, frame: &PackedFrame) -> Result<(), FrameProblem> {
        let Some(&(page_width, page_height)) = self.page_sizes_px.get(frame.page as usize) else {
            return Err(FrameProblem::MissingPage {
                page: frame.page,
                pages: self.page_sizes_px.len(),
            });
        };
        let fits = |position: u32, size: u32, page_side: u32| {
            u64::from(position) + u64::from(size) <= u64::from(page_side)
        };
        if fits(frame.position_px.0, frame.size_px.0, page_width)
            && fits(frame.position_px.1, frame.size_px.1, page_height)
        {
            Ok(())
        } else {
            Err(FrameProblem::OutsidePage)
        }
    }
}

/// What is wrong with a frame, before it is known where it lies.
enum FrameProblem {
    MissingPage { page: u32, pages: usize },
    OutsidePage,
}

impl FrameProblem {
    /// The sprite's problem, for the frame at `frame`.
    fn at(self, frame: FrameLocation) -> SpriteProblem {
        match self {
            Self::MissingPage { page, pages } => SpriteProblem::MissingPage { frame, page, pages },
            Self::OutsidePage => SpriteProblem::FrameOutsidePage { frame },
        }
    }
}

/// Why a packed sprite's description is not valid: the sprite fails to load, and the problem is logged with the
/// description's path.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum SpriteProblem {
    /// The text is not RON, holds a field descriptions do not have, or a value of the wrong type.
    Syntax {
        /// Line of the problem, from 1.
        line: usize,
        /// Column of the problem, from 1.
        column: usize,
        /// What is wrong.
        message: String,
    },
    /// `directions` is 0.
    NoDirection,
    /// The sprite has no animation.
    NoAnimation,
    /// An atlas page has no pixel.
    EmptyPage {
        /// The page, from 0.
        page: usize,
    },
    /// Two animations have the same name.
    DuplicateAnimation {
        /// Their name.
        name: String,
    },
    /// An animation's frame rate is not a number above 0.
    FrameRate {
        /// The animation's name.
        animation: String,
        /// Its frame rate.
        frames_per_second: f32,
    },
    /// An animation does not have frames for each of the sprite's directions.
    DirectionCount {
        /// The animation's name.
        animation: String,
        /// The directions it has frames for.
        found: usize,
        /// The sprite's directions.
        expected: u32,
    },
    /// An animation has no frame.
    NoFrame {
        /// The animation's name.
        animation: String,
    },
    /// A direction of an animation does not have as many frames as its first direction.
    FrameCount {
        /// The animation's name.
        animation: String,
        /// The direction, from 0.
        direction: usize,
        /// Its frames.
        found: usize,
        /// The frames of direction 0.
        expected: usize,
    },
    /// A frame lies on a page the sprite does not have.
    MissingPage {
        /// The frame.
        frame: FrameLocation,
        /// The page it names, from 0.
        page: u32,
        /// The pages of the sprite.
        pages: usize,
    },
    /// A frame reaches beyond the edges of its page.
    FrameOutsidePage {
        /// The frame.
        frame: FrameLocation,
    },
}

impl fmt::Display for SpriteProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax {
                line,
                column,
                message,
            } => write!(f, "line {line}, column {column}: {message}"),
            Self::NoDirection => write!(f, "`directions` is 0, expected at least 1"),
            Self::NoAnimation => write!(f, "no animation, expected at least one"),
            Self::EmptyPage { page } => write!(f, "page {page} has no pixel"),
            Self::DuplicateAnimation { name } => write!(f, "two animations are named `{name}`"),
            Self::FrameRate {
                animation,
                frames_per_second,
            } => write!(
                f,
                "animation `{animation}` plays at {frames_per_second} frames per second, expected above 0"
            ),
            Self::DirectionCount {
                animation,
                found,
                expected,
            } => write!(
                f,
                "animation `{animation}` has frames for {found} directions, expected {expected}"
            ),
            Self::NoFrame { animation } => write!(f, "animation `{animation}` has no frame"),
            Self::FrameCount {
                animation,
                direction,
                found,
                expected,
            } => write!(
                f,
                "animation `{animation}` has {found} frames in direction {direction}, and {expected} in direction 0"
            ),
            Self::MissingPage { frame, page, pages } => {
                write!(
                    f,
                    "{frame} lies on page {page}, past the sprite's {pages} page(s)"
                )
            }
            Self::FrameOutsidePage { frame } => write!(f, "{frame} reaches beyond its page"),
        }
    }
}

impl std::error::Error for SpriteProblem {}

/// Where a frame lies in a packed sprite's animations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameLocation {
    /// The animation's name.
    pub animation: String,
    /// The direction, from 0.
    pub direction: usize,
    /// The frame, from 0.
    pub frame: usize,
}

impl fmt::Display for FrameLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "frame {} of direction {} of animation `{}`",
            self.frame, self.direction, self.animation
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of 10 × 20 pixels at the top left corner of page 0.
    const FRAME: PackedFrame = PackedFrame {
        page: 0,
        position_px: (0, 0),
        size_px: (10, 20),
        anchor_px: (5, 18),
    };

    /// A valid sprite: two directions, a `walk` of three frames, on one page of 64 × 32 pixels.
    fn sprite() -> PackedSprite {
        PackedSprite {
            page_sizes_px: vec![(64, 32)],
            depth_range_m: (-1.0, 1.0),
            directions: 2,
            animations: vec![animation("walk")],
            shadow_mesh: false,
            model: None,
            decals: None,
            decal: false,
            flattens: false,
        }
    }

    fn animation(name: &str) -> PackedAnimation {
        PackedAnimation {
            name: name.to_owned(),
            frames_per_second: 12.0,
            frames: vec![vec![FRAME; 3]; 2],
        }
    }

    /// The problem of `sprite`, decoded from its RON text.
    fn problem(sprite: &PackedSprite) -> SpriteProblem {
        let text = ron::to_string(sprite).expect("test sprites can be written");
        PackedSprite::decode(text.as_bytes()).expect_err("the test sprite is invalid")
    }

    /// The location of the frame 1 of direction 1 of `walk`.
    fn second_frame() -> FrameLocation {
        FrameLocation {
            animation: "walk".to_owned(),
            direction: 1,
            frame: 1,
        }
    }

    #[test]
    fn a_valid_description_loads_as_written() {
        let text = ron::to_string(&sprite()).expect("test sprites can be written");
        assert_eq!(PackedSprite::decode(text.as_bytes()), Ok(sprite()));
    }

    #[test]
    fn text_that_is_no_description_is_refused_with_its_line() {
        let text = "PackedSprite(\n    page_sizes_px: [],\n    color: 3,\n)";
        match PackedSprite::decode(text.as_bytes()) {
            Err(SpriteProblem::Syntax { line, message, .. }) => {
                assert_eq!(line, 3, "{message}");
            }
            other => panic!("expected a syntax problem, got {other:?}"),
        }
    }

    #[test]
    fn a_sprite_needs_directions_animations_and_pages_with_pixels() {
        let no_direction = PackedSprite {
            directions: 0,
            ..sprite()
        };
        assert_eq!(problem(&no_direction), SpriteProblem::NoDirection);
        let no_animation = PackedSprite {
            animations: Vec::new(),
            ..sprite()
        };
        assert_eq!(problem(&no_animation), SpriteProblem::NoAnimation);
        let empty_page = PackedSprite {
            page_sizes_px: vec![(64, 32), (0, 32)],
            ..sprite()
        };
        assert_eq!(problem(&empty_page), SpriteProblem::EmptyPage { page: 1 });
    }

    #[test]
    fn animation_names_are_unique() {
        let twice = PackedSprite {
            animations: vec![animation("walk"), animation("idle"), animation("walk")],
            ..sprite()
        };
        assert_eq!(
            problem(&twice),
            SpriteProblem::DuplicateAnimation {
                name: "walk".to_owned()
            }
        );
    }

    #[test]
    fn frame_rates_are_above_zero() {
        for rate in [0.0, -24.0, f32::INFINITY] {
            let mut stopped = sprite();
            stopped.animations[0].frames_per_second = rate;
            assert!(
                matches!(problem(&stopped), SpriteProblem::FrameRate { .. }),
                "{rate}"
            );
        }
    }

    #[test]
    fn every_direction_has_the_same_frames() {
        let mut missing_direction = sprite();
        missing_direction.animations[0].frames.pop();
        assert_eq!(
            problem(&missing_direction),
            SpriteProblem::DirectionCount {
                animation: "walk".to_owned(),
                found: 1,
                expected: 2,
            }
        );
        let mut uneven = sprite();
        uneven.animations[0].frames[1].pop();
        assert_eq!(
            problem(&uneven),
            SpriteProblem::FrameCount {
                animation: "walk".to_owned(),
                direction: 1,
                found: 2,
                expected: 3,
            }
        );
        let mut empty = sprite();
        empty.animations[0].frames = vec![Vec::new(); 2];
        assert_eq!(
            problem(&empty),
            SpriteProblem::NoFrame {
                animation: "walk".to_owned()
            }
        );
    }

    #[test]
    fn frames_lie_on_a_page_of_the_sprite_within_it() {
        let mut elsewhere = sprite();
        elsewhere.animations[0].frames[1][1].page = 1;
        assert_eq!(
            problem(&elsewhere),
            SpriteProblem::MissingPage {
                frame: second_frame(),
                page: 1,
                pages: 1,
            }
        );
        for (position_px, size_px) in [
            ((60, 0), (10, 20)),
            ((0, 20), (10, 20)),
            ((u32::MAX, 0), (1, 1)),
        ] {
            let mut beyond = sprite();
            beyond.animations[0].frames[1][1] = PackedFrame {
                position_px,
                size_px,
                ..FRAME
            };
            assert_eq!(
                problem(&beyond),
                SpriteProblem::FrameOutsidePage {
                    frame: second_frame()
                },
                "{position_px:?} {size_px:?}"
            );
        }
    }

    #[test]
    fn frames_may_reach_the_edges_of_their_page() {
        let mut cornered = sprite();
        cornered.animations[0].frames[1][1] = PackedFrame {
            position_px: (54, 12),
            ..FRAME
        };
        let text = ron::to_string(&cornered).expect("test sprites can be written");
        assert!(PackedSprite::decode(text.as_bytes()).is_ok());
    }

    #[test]
    fn problems_name_what_is_wrong_and_where() {
        assert_eq!(
            SpriteProblem::MissingPage {
                frame: second_frame(),
                page: 3,
                pages: 1,
            }
            .to_string(),
            "frame 1 of direction 1 of animation `walk` lies on page 3, past the sprite's 1 page(s)"
        );
    }
}
