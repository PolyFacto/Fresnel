//! The animator: the component that plays an animation on the sprite of its entity.

use std::time::Duration;

use fresnel_assets::{Assets, Handle, Image, LoadState};
use fresnel_ecs::{Component, SerialiseMode};
use fresnel_math::Vec2;
use fresnel_render::Sprite;
use serde::{Deserialize, Serialize};

use crate::{Animation, PlayMode};

/// The speed of a new animator: the timing of the animation file.
const DEFAULT_SPEED: f32 = 1.0;

/// The direction a new animator faces.
const DEFAULT_FACING: Vec2 = Vec2::X;

/// Plays an [`Animation`] on the [`Sprite`] of its entity.
///
/// Each frame, [`play_animations`] advances the time of the animation, then sets the image of
/// the sprite to the sheet of the animation and its region to the frame shown, in the
/// direction the entity faces. The other fields of the sprite, such as its placement and its
/// anchor, stay the game's.
///
/// A system switches to another animation with [`play`](Self::play), and turns the entity with
/// [`facing`](Self::facing).
///
/// Like the sprite, the animator is part of the presentation: snapshots leave it out.
///
/// The formats of the ECS hold it under the name `animator`: its animation, as the path of its
/// file (see [`Assets::writing`](fresnel_assets::Assets::writing)), its speed and the direction it
/// faces. In a scene, the speed and the direction can be left out, and take the values
/// [`Animator::new`] gives them. The animation read plays from its start.
///
/// ```ron
/// "animator": (animation: "anims/hero_walk.anim", facing: (0.0, 1.0)),
/// ```
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "AnimatorData", into = "AnimatorData")]
pub struct Animator {
    animation: Handle<Animation>,
    /// How fast the animation plays: `1.0`, by default, at the timing of its file, `2.0` twice as
    /// fast, `0.0` paused. A negative or non-finite speed pauses it too.
    pub speed: f32,
    /// The direction the entity faces, on the ground plane, in world units: `+x` and `+y`. Its
    /// length does not matter. The animation shows the row of its sheet closest to it (see
    /// [`Animation`]); when it is zero, the animation keeps the last direction it showed, so a
    /// game can copy the velocity of a character into it. Changing it keeps the time of the
    /// animation.
    pub facing: Vec2,
    /// The time since the start of the animation, within its duration.
    time: Duration,
    /// The frame shown.
    frame: u32,
    /// The direction shown, the row of the sheet.
    direction: u32,
    /// Whether an animation played once showed its last frame for its whole duration.
    finished: bool,
    /// The handle of the sheet of the animation, once asked for to the assets.
    sheet: Option<Handle<Image>>,
}

impl Component for Animator {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("animator");
}

/// What the formats of the ECS hold of an [`Animator`]: what it plays, and not where it is.
#[derive(Serialize, Deserialize)]
#[serde(rename = "Animator")]
struct AnimatorData {
    animation: Handle<Animation>,
    #[serde(default = "default_speed")]
    speed: f32,
    #[serde(default = "default_facing")]
    facing: Vec2,
}

fn default_speed() -> f32 {
    DEFAULT_SPEED
}

fn default_facing() -> Vec2 {
    DEFAULT_FACING
}

impl From<AnimatorData> for Animator {
    fn from(data: AnimatorData) -> Self {
        Self {
            speed: data.speed,
            facing: data.facing,
            ..Self::new(data.animation)
        }
    }
}

impl From<Animator> for AnimatorData {
    fn from(animator: Animator) -> Self {
        Self {
            animation: animator.animation,
            speed: animator.speed,
            facing: animator.facing,
        }
    }
}

impl Animator {
    /// An animator that plays `animation` from its start, at the speed `1.0`, facing `+x`.
    #[must_use]
    pub fn new(animation: Handle<Animation>) -> Self {
        Self {
            animation,
            speed: DEFAULT_SPEED,
            facing: DEFAULT_FACING,
            time: Duration::ZERO,
            frame: 0,
            direction: 0,
            finished: false,
            sheet: None,
        }
    }

    /// The same animator, facing `facing`.
    #[must_use]
    pub fn with_facing(self, facing: Vec2) -> Self {
        Self { facing, ..self }
    }

    /// The animation played.
    #[must_use]
    pub fn animation(&self) -> Handle<Animation> {
        self.animation
    }

    /// Plays `animation` from its start, unless it is already the one played: playing the walk
    /// every frame while the character walks does not start it again.
    ///
    /// Until the sheet of the new animation is loaded, the sprite keeps the frame it shows, and the
    /// new animation waits at its start.
    pub fn play(&mut self, animation: Handle<Animation>) {
        if animation != self.animation {
            self.animation = animation;
            self.sheet = None;
            self.restart();
        }
    }

    /// Plays the animation again from its start.
    pub fn restart(&mut self) {
        self.time = Duration::ZERO;
        self.frame = 0;
        self.finished = false;
    }

    /// The time since the start of the animation. A looping animation counts it again from zero
    /// each time it starts again.
    #[must_use]
    pub fn time(&self) -> Duration {
        self.time
    }

    /// The frame shown, as of the last [`play_animations`].
    #[must_use]
    pub fn frame(&self) -> u32 {
        self.frame
    }

    /// The direction shown, the row of the sheet, as of the last [`play_animations`].
    #[must_use]
    pub fn direction(&self) -> u32 {
        self.direction
    }

    /// Whether the animation is played once and is over: its last frame was shown for its whole
    /// duration. Always `false` for a looping animation.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Advances the animation by `delta`, and shows its frame on `sprite`.
    ///
    /// Leaves the sprite as it is, and the time of the animation where it is, while the animation
    /// or its sheet is loading, or if one of them failed to load.
    fn update(
        &mut self,
        sprite: &mut Sprite,
        assets: &mut Assets,
        reloaded: &[Handle<Animation>],
        delta: Duration,
    ) {
        if reloaded.contains(&self.animation) {
            // Its sheet may have changed.
            self.sheet = None;
        }
        let sheet = if let Some(sheet) = self.sheet {
            sheet
        } else {
            let Some(animation) = assets.get(self.animation) else {
                return;
            };
            let path = animation.sheet().to_path_buf();
            *self.sheet.insert(assets.load::<Image>(path))
        };
        // The time starts once the animation can be shown: an animation played once is not over
        // before its first frame is seen.
        if assets.state(sheet) != LoadState::Loaded {
            return;
        }
        let Some(animation) = assets.get(self.animation) else {
            return;
        };
        self.advance(animation, delta);
        sprite.image = sheet;
        sprite.region = Some(animation.region(self.frame, self.direction));
    }

    /// Advances the time of `animation` by `delta` times the speed, and finds the frame and the
    /// direction shown.
    fn advance(&mut self, animation: &Animation, delta: Duration) {
        let step = Duration::try_from_secs_f64(delta.as_secs_f64() * f64::from(self.speed))
            .unwrap_or(Duration::ZERO);
        let duration = animation.duration();
        let time = self.time.saturating_add(step);
        match animation.mode() {
            PlayMode::Loop => {
                self.time = rem(time, duration);
                self.finished = false;
            }
            PlayMode::Once => {
                self.time = time.min(duration);
                self.finished = self.time == duration;
            }
        }
        self.frame = animation.frame_at(self.time);
        if let Some(direction) = animation.direction_of(self.facing) {
            self.direction = direction;
        }
        // A reloaded animation may have fewer directions than the last one shown.
        self.direction = self.direction.min(animation.directions() - 1);
    }
}

/// The remainder of `time` divided by `duration`, which is not zero.
fn rem(time: Duration, duration: Duration) -> Duration {
    let nanos = time.as_nanos() % duration.as_nanos();
    Duration::from_nanos(u64::try_from(nanos).expect("below a duration, which fits in a `u64`"))
}

/// Plays the animation of each animator on its sprite, `delta` after the previous call: advances
/// its time, then sets the image of the sprite to the sheet of the animation, and its region to
/// the frame shown in the direction the entity faces.
///
/// Called once per frame, after the update of the assets. The engine runs it at the end of the
/// frame schedule, after the systems of the game. It asks `assets` for the sheet of an animation
/// the first time it plays, and again when the animation is reloaded.
pub fn play_animations<'a>(
    animators: impl IntoIterator<Item = (&'a mut Animator, &'a mut Sprite)>,
    assets: &mut Assets,
    delta: Duration,
) {
    fresnel_profile::zone!("animate sprites");
    // Empty, without allocating, unless an animation file changed.
    let reloaded: Vec<Handle<Animation>> = assets.reloaded::<Animation>().collect();
    for (animator, sprite) in animators {
        animator.update(sprite, assets, &reloaded, delta);
    }
}
