//! The camera (presentation): it follows the player's ball, gliding after it; while the ball rests, the player looks
//! around the hole, and the camera glides back to the ball when it is shot, or on asking.
//!
//! - **Keyboard**: W, A, S, D (Z, Q, S, D on AZERTY, the keys being physical) or the arrows move the view across the
//!   screen; **mouse**: dragging with the middle button holds the ground under the cursor; **gamepad**: the right
//!   stick moves the view.
//! - Space or the right stick's press brings the view back to the ball.
//!
//! The view never leaves the hole: its center stays over the pieces of the course.

use fresnel_app::{FrameTime, Position};
use fresnel_core::math::{UVec2, Vec2, Vec3};
use fresnel_ecs::{Query, Res, ResMut, Resource, With};
use fresnel_input::{
    Actions, AxisAction, Bindings, ButtonAction, ButtonAxis, ButtonInput, GamepadButton,
    GamepadStick, KeyCode, MouseButton,
};
use fresnel_physics::{Ball, StaticCollider};
use fresnel_platform::WindowState;
use fresnel_render::{Camera, CameraView};

use crate::ball::PlayerBall;

const PAN: AxisAction = AxisAction::new("camera.pan");
const DRAG: ButtonAction = ButtonAction::new("camera.drag");
const RECENTER: ButtonAction = ButtonAction::new("camera.recenter");

/// How fast the keys and the stick move the view, in heights of the view per second: across the hole in a few
/// seconds.
const PAN_VIEWS_PER_SEC: f32 = 0.6;
/// How long the camera takes to catch up with the ball, and to come back to it, in seconds: e (2.7) times closer
/// after that long. Long enough to glide, short enough to keep a fast ball on the screen.
const FOLLOW_SECS: f32 = 0.25;
const RECENTER_SECS: f32 = 0.2;
/// Closer than this to the ball, in meters, the view is back on it.
const RECENTERED_M: f32 = 0.005;
/// How far past the pieces' centers the view's center may go, in meters: half a tile, to the edge of the course.
const BOUNDS_MARGIN_M: f32 = 0.5;
/// The lowest the view looks, in meters: the foot of the pieces. A ball falling off the hole is not followed down.
const LOWEST_M: f32 = 0.0;

/// Binds the controls: W, A, S, D, the arrows and the right stick move the view, the middle button drags it, Space and
/// the right stick's press bring it back to the ball.
pub fn bind(bindings: &mut Bindings) {
    let key = ButtonInput::Key;
    bindings.bind_axis(
        PAN,
        ButtonAxis {
            up: key(KeyCode::KeyW),
            down: key(KeyCode::KeyS),
            left: key(KeyCode::KeyA),
            right: key(KeyCode::KeyD),
        },
    );
    bindings.bind_axis(
        PAN,
        ButtonAxis {
            up: key(KeyCode::ArrowUp),
            down: key(KeyCode::ArrowDown),
            left: key(KeyCode::ArrowLeft),
            right: key(KeyCode::ArrowRight),
        },
    );
    bindings.bind_axis(PAN, GamepadStick::Right);
    bindings.bind_button(DRAG, ButtonInput::Mouse(MouseButton::Middle));
    bindings.bind_button(RECENTER, key(KeyCode::Space));
    bindings.bind_button(
        RECENTER,
        ButtonInput::Gamepad(GamepadButton::RightStickPress),
    );
}

/// Where the camera looks, a resource: the point following the ball, and how far the player moved the view from it.
#[derive(Default)]
pub struct HoleCamera {
    /// The point gliding after the ball, once the ball is seen.
    follow: Option<Vec3>,
    /// The view's offset from [`follow`](Self::follow), on the ground, in meters.
    look: Vec2,
    /// The point of the ground the cursor holds while the middle button drags the view.
    held: Option<Vec3>,
    /// Whether the view is gliding back to the ball.
    is_recentering: bool,
}

impl Resource for HoleCamera {}

/// The frame's input, for the camera.
struct Controls<'a> {
    actions: &'a Actions,
    viewport: UVec2,
    frame_secs: f32,
}

/// Presentation: follows the player's ball, lets the player look around while it rests, keeps the view over the hole.
pub fn follow(
    (actions, window, time): (Res<Actions>, Res<WindowState>, Res<FrameTime>),
    balls: Query<(&Position, Option<&Ball>), With<PlayerBall>>,
    pieces: Query<&Position, With<StaticCollider>>,
    mut state: ResMut<HoleCamera>,
    mut camera: ResMut<Camera>,
) {
    let Some((position, ball)) = balls.iter().next() else {
        return;
    };
    let mut ball_at = position.interpolated(time.interpolation());
    ball_at.z = ball_at.z.max(LOWEST_M);
    let controls = Controls {
        actions: &actions,
        viewport: UVec2::new(window.width(), window.height()),
        frame_secs: time.frame_secs(),
    };
    // A ball out of play (in the cup) is still.
    let is_moving = ball.is_some_and(|ball| !ball.is_at_rest());
    state.update(&controls, ball_at, is_moving, &mut camera);
    if let Some((low, high)) = bounds(&pieces) {
        state.keep_within(low, high);
    }
    camera.target = state.target();
}

impl HoleCamera {
    /// Moves the view for a frame of `controls`, the ball at `ball_at`, moving or not, seen through `camera`.
    fn update(&mut self, controls: &Controls, ball_at: Vec3, is_moving: bool, camera: &mut Camera) {
        let follow = self.follow.get_or_insert(ball_at);
        *follow = follow.lerp(ball_at, glide(controls.frame_secs, FOLLOW_SECS));
        let actions = controls.actions;
        if is_moving || actions.just_pressed(RECENTER) {
            self.is_recentering = true;
            self.held = None;
        }
        if !is_moving {
            self.look_around(controls, camera);
        }
        if self.is_recentering {
            self.look = self
                .look
                .lerp(Vec2::ZERO, glide(controls.frame_secs, RECENTER_SECS));
            if self.look.length() < RECENTERED_M {
                self.look = Vec2::ZERO;
                self.is_recentering = false;
            }
        }
    }

    /// Moves the view with the keys, the stick and the middle button.
    fn look_around(&mut self, controls: &Controls, camera: &mut Camera) {
        let actions = controls.actions;
        let pan = actions.axis(PAN);
        if pan != Vec2::ZERO {
            self.is_recentering = false;
            let speed_m_per_s = PAN_VIEWS_PER_SEC * camera.view_height;
            self.look += camera.angle.ground_direction(pan) * (speed_m_per_s * controls.frame_secs);
        }
        if !actions.is_pressed(DRAG) {
            self.held = None;
            return;
        }
        // Seen from where the camera looks now: the ground under the cursor stays under it.
        camera.target = self.target();
        let view = camera.view(controls.viewport);
        let level = self.target();
        let Some(under_cursor) = actions
            .cursor()
            .and_then(|cursor| on_level(&view, cursor, level))
        else {
            return;
        };
        match self.held {
            Some(held) => self.look += (held - under_cursor).truncate(),
            None => {
                self.held = Some(under_cursor);
                self.is_recentering = false;
            }
        }
    }

    /// Keeps the view's center within `low` and `high` on the ground.
    fn keep_within(&mut self, low: Vec2, high: Vec2) {
        let Some(follow) = self.follow else {
            return;
        };
        let ground = follow.truncate();
        self.look = (ground + self.look).clamp(low, high) - ground;
    }

    /// Where the camera looks.
    fn target(&self) -> Vec3 {
        self.follow.unwrap_or_default() + self.look.extend(0.0)
    }
}

/// The share of the way a gliding value moves in `frame_secs`, getting e times closer every `secs`.
fn glide(frame_secs: f32, secs: f32) -> f32 {
    1.0 - (-frame_secs / secs).exp()
}

/// The point at the height of `level` under `pixel`.
fn on_level(view: &CameraView, pixel: Vec2, level: Vec3) -> Option<Vec3> {
    view.screen_ray(pixel).intersect_plane(level, Vec3::Z)
}

/// The corners of the box, on the ground, the view's center stays in: over the pieces of the course, if any.
fn bounds(pieces: &Query<&Position, With<StaticCollider>>) -> Option<(Vec2, Vec2)> {
    let mut centers = pieces.iter().map(|position| position.current.truncate());
    let first = centers.next()?;
    let (low, high) = centers.fold((first, first), |(low, high), center| {
        (low.min(center), high.max(center))
    });
    Some((low - BOUNDS_MARGIN_M, high + BOUNDS_MARGIN_M))
}
