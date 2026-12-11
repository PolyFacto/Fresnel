//! Aiming (input schedule): the player aims a shot with the mouse or a gamepad, and the shot goes to the simulation as
//! a command.
//!
//! - **Mouse**: press near the ball, pull back as with a slingshot, release: the ball leaves away from the cursor,
//!   the harder the farther the cursor is from it. Bringing the cursor back onto the ball, or right click, cancels.
//! - **Gamepad**: the left stick turns the aim, which stays where it was left; holding A / ✕ fills the strength,
//!   which rises to the strongest shot and falls back, again and again; releasing shoots. B / ○ cancels.
//!
//! Every control is an action, rebindable like any other (docs/architecture/input.md). The cursor is taken on the
//! ball's level: on a rail or a slope beside it, the aim does not jump.

use fresnel_app::{InputCommands, Position, SimulationTime};
use fresnel_core::math::{UVec2, Vec2, Vec3};
use fresnel_ecs::{Query, Res, ResMut, Resource, With};
use fresnel_input::{
    Actions, AxisAction, Bindings, ButtonAction, ButtonInput, GamepadButton, GamepadStick,
    InputDevice, KeyCode, MouseButton,
};
use fresnel_physics::Ball;
use fresnel_platform::WindowState;
use fresnel_render::{Camera, CameraView};

use crate::ball::{BallCommand, PlayerBall, Shot};

const DRAG: ButtonAction = ButtonAction::new("aim.drag");
const CHARGE: ButtonAction = ButtonAction::new("aim.charge");
const CANCEL: ButtonAction = ButtonAction::new("aim.cancel");
const DIRECTION: AxisAction = AxisAction::new("aim.direction");
const REPLAY: ButtonAction = ButtonAction::new("demo.replay");
const RESET: ButtonAction = ButtonAction::new("demo.reset");

/// How far from the ball a press may start pulling it back, on the ground, in meters: generous, the ball being
/// a few pixels wide.
const GRAB_RADIUS_M: f32 = 0.4;
/// How far the cursor is pulled back from the ball for the strongest shot, on the ground, in meters.
const MAX_PULL_M: f32 = 1.0;
/// The weakest shot sent: weaker, releasing cancels the shot.
const MIN_STRENGTH: f32 = 0.05;
/// Seconds the gamepad's strength takes to rise from nothing to the strongest shot, or to fall back.
const CHARGE_SECS: f32 = 1.2;
/// Length of the screen direction the stick's is measured along, in pixels: any length gives the same direction.
const STICK_REACH_PX: f32 = 100.0;
/// Where the gamepad aims before the stick is first pushed: along +Y, down the hole from the tee.
const FIRST_STICK_DIRECTION: Vec2 = Vec2::Y;

/// Binds the controls: the left button pulls, the right button and Escape cancel; the left stick aims, A / ✕
/// charges, B / ○ cancels. R or Y / △ replays the last shot, T or X / □ puts the ball back on the tee.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(DRAG, ButtonInput::Mouse(MouseButton::Left));
    bindings.bind_button(CHARGE, ButtonInput::Gamepad(GamepadButton::South));
    bindings.bind_button(CANCEL, ButtonInput::Mouse(MouseButton::Right));
    bindings.bind_button(CANCEL, ButtonInput::Key(KeyCode::Escape));
    bindings.bind_button(CANCEL, ButtonInput::Gamepad(GamepadButton::East));
    bindings.bind_axis(DIRECTION, GamepadStick::Left);
    bindings.bind_button(REPLAY, ButtonInput::Key(KeyCode::KeyR));
    bindings.bind_button(REPLAY, ButtonInput::Gamepad(GamepadButton::North));
    bindings.bind_button(RESET, ButtonInput::Key(KeyCode::KeyT));
    bindings.bind_button(RESET, ButtonInput::Gamepad(GamepadButton::West));
}

/// What the player is doing with the aim.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// Nothing yet.
    Idle,
    /// Pulling the ball back with the mouse.
    Pulling,
    /// Holding the gamepad's charge button, for that many seconds.
    Charging { held_secs: f32 },
}

/// The aim, a resource: what the player is doing, where the gamepad aims, and where the ball rests.
pub struct Aim {
    mode: Mode,
    /// The direction the gamepad aims at, on the ground, of length 1.
    stick_direction: Vec2,
    /// The center of the ball, while it rests: there is nothing to aim while it rolls.
    ball: Option<Vec3>,
}

impl Resource for Aim {}

impl Default for Aim {
    fn default() -> Self {
        Self {
            mode: Mode::Idle,
            stick_direction: FIRST_STICK_DIRECTION,
            ball: None,
        }
    }
}

impl Aim {
    /// The center of the ball, while it rests.
    pub fn ball(&self) -> Option<Vec3> {
        self.ball
    }

    /// The shot the player is aiming now, if any: what releasing would send. With a gamepad, the direction shows
    /// before the strength is charged, as a shot of strength 0.
    pub fn shown(&self, actions: &Actions, view: &CameraView) -> Option<Shot> {
        let ball = self.ball?;
        match self.mode {
            Mode::Pulling => pulled_shot(actions.cursor()?, view, ball),
            Mode::Charging { held_secs } => Some(Shot {
                direction: self.stick_direction,
                strength: charged_strength(held_secs),
            }),
            Mode::Idle if matches!(actions.last_device(), InputDevice::Gamepad(_)) => Some(Shot {
                direction: self.stick_direction,
                strength: 0.0,
            }),
            Mode::Idle => None,
        }
    }

    /// Follows the player's actions for one tick: turns the stick's aim, starts, charges, cancels or releases a
    /// shot, and returns the shot released, if any.
    fn update(
        &mut self,
        actions: &Actions,
        view: &CameraView,
        ball: Vec3,
        step_secs: f32,
    ) -> Option<Shot> {
        let stick = actions.axis(DIRECTION);
        if let Some(direction) = ground_direction(view, ball, stick) {
            self.stick_direction = direction;
        }
        if actions.just_pressed(CANCEL) {
            self.mode = Mode::Idle;
        }
        if self.mode == Mode::Idle {
            if actions.just_pressed(DRAG) && grabs(actions.cursor(), view, ball) {
                self.mode = Mode::Pulling;
            } else if actions.just_pressed(CHARGE) {
                self.mode = Mode::Charging { held_secs: 0.0 };
            }
        }
        match self.mode {
            Mode::Pulling if actions.just_released(DRAG) => {
                self.mode = Mode::Idle;
                pulled_shot(actions.cursor()?, view, ball)
            }
            Mode::Charging { held_secs } if actions.just_released(CHARGE) => {
                self.mode = Mode::Idle;
                strong_enough(Shot {
                    direction: self.stick_direction,
                    strength: charged_strength(held_secs),
                })
            }
            Mode::Charging { held_secs } => {
                self.mode = Mode::Charging {
                    held_secs: held_secs + step_secs,
                };
                None
            }
            Mode::Idle | Mode::Pulling => None,
        }
    }
}

/// Input schedule: follows the aim while the ball rests, and sends the shot released.
pub fn send_shots(
    actions: Res<Actions>,
    window: Res<WindowState>,
    camera: Res<Camera>,
    time: Res<SimulationTime>,
    balls: Query<(&Ball, &Position), With<PlayerBall>>,
    mut aim: ResMut<Aim>,
    mut commands: ResMut<InputCommands<BallCommand>>,
) {
    let resting = balls
        .iter()
        .find(|(ball, _)| ball.is_at_rest())
        .map(|(_, position)| position.current);
    aim.ball = resting;
    let Some(ball) = resting else {
        aim.mode = Mode::Idle;
        return;
    };
    let view = camera.view(UVec2::new(window.width(), window.height()));
    if let Some(shot) = aim.update(&actions, &view, ball, time.step_secs()) {
        commands.send(BallCommand::Shoot(shot));
    }
}

/// Input schedule: sends the demo's replays and resets.
pub fn send_demo_commands(actions: Res<Actions>, mut commands: ResMut<InputCommands<BallCommand>>) {
    if actions.just_pressed(REPLAY) {
        commands.send(BallCommand::Replay);
    }
    if actions.just_pressed(RESET) {
        commands.send(BallCommand::Reset);
    }
}

/// The point on the ball's level under `pixel`.
fn on_ball_level(view: &CameraView, pixel: Vec2, ball: Vec3) -> Option<Vec3> {
    view.screen_ray(pixel).intersect_plane(ball, Vec3::Z)
}

/// Whether a press at `cursor` grabs the ball.
fn grabs(cursor: Option<Vec2>, view: &CameraView, ball: Vec3) -> bool {
    cursor
        .and_then(|cursor| on_ball_level(view, cursor, ball))
        .is_some_and(|point| point.distance(ball) <= GRAB_RADIUS_M)
}

/// The shot of the ball pulled back to `cursor`: away from it, as strong as it is far; `None` if too weak.
fn pulled_shot(cursor: Vec2, view: &CameraView, ball: Vec3) -> Option<Shot> {
    let pull = (ball - on_ball_level(view, cursor, ball)?).truncate();
    strong_enough(Shot {
        direction: pull.try_normalize()?,
        strength: (pull.length() / MAX_PULL_M).min(1.0),
    })
}

/// `shot`, unless it is too weak to send.
fn strong_enough(shot: Shot) -> Option<Shot> {
    (shot.strength >= MIN_STRENGTH).then_some(shot)
}

/// The strength after holding the charge button `held_secs`: rising to 1 in [`CHARGE_SECS`], falling back to 0
/// in as long, and again.
fn charged_strength(held_secs: f32) -> f32 {
    let cycle = (held_secs / CHARGE_SECS) % 2.0;
    if cycle <= 1.0 { cycle } else { 2.0 - cycle }
}

/// The direction on the ground that shows on the screen as `screen` does from the ball, x going right and y up:
/// pushing the stick towards a point of the screen aims at it. `None` while the stick is centered.
fn ground_direction(view: &CameraView, ball: Vec3, screen: Vec2) -> Option<Vec2> {
    let screen = screen.try_normalize()?;
    let pixel = view.world_to_screen(ball) + Vec2::new(screen.x, -screen.y) * STICK_REACH_PX;
    (on_ball_level(view, pixel, ball)? - ball)
        .truncate()
        .try_normalize()
}
