//! The animator: the component that plays an animation on the sprite of its entity.

use std::path::Path;
use std::time::Duration;

use fresnel_assets::{Assets, DepthMap, Handle, Image, LoadState};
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
/// An animation with a [depth sheet](Animation::depth_sheet) also sets the depth map of the
/// sprite to it: the region shows the depths of the frame. An animation without one leaves the
/// depth map of the game: the animator keeps the depth map the sprite had before its first
/// animation with a depth sheet, and gives it back to the sprite when an animation without one
/// plays.
///
/// A system switches to another animation with [`play`](Self::play), and turns the entity with
/// [`facing`](Self::facing).
///
/// Like the sprite, the animator is part of the presentation: snapshots leave it out.
///
/// The formats of the ECS hold it under the name `animator`: its animation, as the path of its
/// file (see [`Assets::writing`](fresnel_assets::Assets::writing)), its speed, the direction it
/// faces, and, under the name `game_depth_map`, the depth map of the game it keeps while it shows
/// a depth sheet: `Kept(Some("images/hero_depth.png"))`, or `Kept(None)` when the game gave the
/// sprite no depth map, and `OnSprite` when it shows none. In a scene, the fields other than the
/// animation can be left out, and take the values [`Animator::new`] gives them. The animation read
/// plays from its start.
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
    /// The sheets of the animation, once asked for to the assets.
    sheets: Option<Sheets>,
    /// Where the depth map the game gave the sprite is.
    game_depth_map: GameDepthMap,
}

/// Where the depth map the game gave a sprite is: on the sprite, or kept by its animator while it
/// shows a depth sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum GameDepthMap {
    /// On the sprite: the animator shows no depth sheet.
    #[default]
    OnSprite,
    /// Kept by the animator, which shows a depth sheet, and gives it back to the sprite when an
    /// animation without one plays: the depth map, or `None` for none.
    Kept(Option<Handle<DepthMap>>),
}

/// The sheets of an animation, asked for to the assets.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sheets {
    image: Handle<Image>,
    depth: Option<Handle<DepthMap>>,
}

impl Sheets {
    /// Asks `assets` for the sheets of `animation`.
    fn load(animation: Handle<Animation>, assets: &mut Assets) -> Option<Self> {
        let animation = assets.get(animation)?;
        let image = animation.sheet().to_path_buf();
        let depth = animation.depth_sheet().map(Path::to_path_buf);
        Some(Self {
            image: assets.load::<Image>(image),
            depth: depth.map(|depth| assets.load::<DepthMap>(depth)),
        })
    }

    /// Whether every sheet is loaded.
    fn are_loaded(self, assets: &Assets) -> bool {
        assets.state(self.image) == LoadState::Loaded
            && self
                .depth
                .is_none_or(|depth| assets.state(depth) == LoadState::Loaded)
    }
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
    #[serde(default)]
    game_depth_map: GameDepthMap,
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
            game_depth_map: data.game_depth_map,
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
            game_depth_map: animator.game_depth_map,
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
            sheets: None,
            game_depth_map: GameDepthMap::OnSprite,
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
    /// Until the sheets of the new animation are loaded, the sprite keeps the frame and the depths
    /// it shows, and the new animation waits at its start.
    pub fn play(&mut self, animation: Handle<Animation>) {
        if animation != self.animation {
            self.animation = animation;
            self.sheets = None;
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
    /// or one of its sheets is loading, or if one of them failed to load.
    fn update(
        &mut self,
        sprite: &mut Sprite,
        assets: &mut Assets,
        reloaded: &[Handle<Animation>],
        delta: Duration,
    ) {
        if reloaded.contains(&self.animation) {
            // Its sheets may have changed.
            self.sheets = None;
        }
        let sheets = if let Some(sheets) = self.sheets {
            sheets
        } else {
            let Some(sheets) = Sheets::load(self.animation, assets) else {
                return;
            };
            *self.sheets.insert(sheets)
        };
        // The time starts once the animation can be shown: an animation played once is not over
        // before its first frame is seen.
        if !sheets.are_loaded(assets) {
            return;
        }
        let Some(animation) = assets.get(self.animation) else {
            return;
        };
        self.advance(animation, delta);
        sprite.image = sheets.image;
        sprite.region = Some(animation.region(self.frame, self.direction));
        self.show_depth_sheet(sprite, sheets.depth);
    }

    /// Sets the depth map of `sprite` to `depth_sheet`, keeping the depth map of the game, or
    /// gives it back when there is no depth sheet.
    fn show_depth_sheet(&mut self, sprite: &mut Sprite, depth_sheet: Option<Handle<DepthMap>>) {
        match (depth_sheet, self.game_depth_map) {
            (Some(depth_sheet), game_depth_map) => {
                if game_depth_map == GameDepthMap::OnSprite {
                    self.game_depth_map = GameDepthMap::Kept(sprite.depth_map);
                }
                sprite.depth_map = Some(depth_sheet);
            }
            (None, GameDepthMap::Kept(depth_map)) => {
                sprite.depth_map = depth_map;
                self.game_depth_map = GameDepthMap::OnSprite;
            }
            (None, GameDepthMap::OnSprite) => {}
        }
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
/// its time, then sets the image of the sprite to the sheet of the animation, its region to the
/// frame shown in the direction the entity faces, and its depth map to the depth sheet of the
/// animation, if it has one.
///
/// Called once per frame, after the update of the assets. The engine runs it at the end of the
/// frame schedule, after the systems of the game. It asks `assets` for the sheets of an animation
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
