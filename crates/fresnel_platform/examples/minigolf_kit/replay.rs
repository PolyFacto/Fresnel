//! Replaying shots (simulation): the kit demo records the player's last shot so that it can be replayed from its
//! command, coming to rest at the same place, bit for bit; it puts the ball back on the tee, and back where its shot
//! left from when it falls off the hole.

use fresnel_app::{InputCommands, Position};
use fresnel_core::info;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, Query, Res, ResMut, Resource, With};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, GamepadButton, KeyCode};
use fresnel_physics::{Ball, BallEvent, BallEvents};

use crate::ball::{PlayerBall, Shot, TEE};

const REPLAY: ButtonAction = ButtonAction::new("demo.replay");
const RESET: ButtonAction = ButtonAction::new("demo.reset");

/// Height under which the ball has fallen off the hole, in meters.
const FALLEN_M: f32 = -1.0;

/// The kit demo's commands to the ball, besides the shots.
#[derive(Clone, Copy, Debug)]
pub enum DemoCommand {
    /// Puts the ball back where the last shot left from, and sends that shot again.
    Replay,
    /// Puts the ball back on the tee.
    Reset,
}

/// Binds R or Y / △ to replay the last shot, T or X / □ to put the ball back on the tee.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(REPLAY, ButtonInput::Key(KeyCode::KeyR));
    bindings.bind_button(REPLAY, ButtonInput::Gamepad(GamepadButton::North));
    bindings.bind_button(RESET, ButtonInput::Key(KeyCode::KeyT));
    bindings.bind_button(RESET, ButtonInput::Gamepad(GamepadButton::West));
}

/// Input schedule: sends the demo's replays and resets.
pub fn send_commands(actions: Res<Actions>, mut commands: ResMut<InputCommands<DemoCommand>>) {
    if actions.just_pressed(REPLAY) {
        commands.send(DemoCommand::Replay);
    }
    if actions.just_pressed(RESET) {
        commands.send(DemoCommand::Reset);
    }
}

/// The last shot: where it left from, the shot itself, and where it came to rest, once it has.
#[derive(Clone, Copy)]
struct RecordedShot {
    start: Vec3,
    shot: Shot,
    landing: Option<Vec3>,
}

/// The last shot the ball received, whether the ball is rolling from it, and whether it is replaying it.
#[derive(Default)]
pub struct ShotRecord {
    last: Option<RecordedShot>,
    is_rolling: bool,
    is_replaying: bool,
}

impl Resource for ShotRecord {}

/// Simulation, after the engine moved the ball and before the player's shots reach it: records where its shot came
/// to rest, puts it back where its shot left from if it fell off the hole, records the shot it is about to receive,
/// then applies the demo's commands, which move it from the next tick.
pub fn simulate(
    events: Res<BallEvents>,
    (shots, commands): (Res<InputCommands<Shot>>, Res<InputCommands<DemoCommand>>),
    mut record: ResMut<ShotRecord>,
    mut balls: Query<(Entity, &mut Ball, &mut Position), With<PlayerBall>>,
) {
    for (entity, ball, position) in balls.iter_mut() {
        if events
            .current()
            .any(|&event| event == (entity, BallEvent::Rest))
        {
            record.land(position.current);
        }
        if has_fallen(position.current) {
            info!("the ball fell off the hole");
            record.land(position.current);
            let start = record.last.map_or(TEE, |last| last.start);
            position.teleport(start);
            *ball = Ball::new();
        }
        if let Some(&shot) = shots.current().next().filter(|_| ball.is_at_rest()) {
            record.shoot(position.current, shot);
        }
        for &command in commands.current() {
            apply(command, ball, position, &mut record);
        }
    }
}

/// Applies `command` to the ball standing at `position`.
fn apply(command: DemoCommand, ball: &mut Ball, position: &mut Position, record: &mut ShotRecord) {
    match command {
        DemoCommand::Replay => {
            let Some(last) = record.last else {
                info!("no shot to replay yet");
                return;
            };
            info!("replaying the last shot from its command");
            position.teleport(last.start);
            *ball = Ball::new();
            ball.shoot(last.shot.velocity());
            record.is_rolling = true;
            record.is_replaying = true;
        }
        DemoCommand::Reset => {
            position.teleport(TEE);
            *ball = Ball::new();
            record.is_rolling = false;
        }
    }
}

impl ShotRecord {
    /// The ball, resting at `start`, is shot with `shot`.
    fn shoot(&mut self, start: Vec3, shot: Shot) {
        self.last = Some(RecordedShot {
            start,
            shot,
            landing: None,
        });
        self.is_rolling = true;
        self.is_replaying = false;
    }

    /// The ball came to rest at `at`, or fell off the hole there: records the landing of a shot, or compares a
    /// replay's with it.
    fn land(&mut self, at: Vec3) {
        let Some(last) = self.last.as_mut().filter(|_| self.is_rolling) else {
            return;
        };
        self.is_rolling = false;
        match (self.is_replaying, last.landing) {
            (true, Some(landing)) => {
                let is_same =
                    at.to_array().map(f32::to_bits) == landing.to_array().map(f32::to_bits);
                if is_same {
                    info!("replay came to rest at {at:?}: the same place, bit for bit");
                } else {
                    info!(
                        "replay came to rest at {at:?}, not at {landing:?}: the shot did not replay"
                    );
                }
            }
            _ => {
                info!("the ball came to rest at {at:?}");
                last.landing = Some(at);
            }
        }
        self.is_replaying = false;
    }
}

/// Whether a ball whose center is at `center` has fallen off the hole.
pub fn has_fallen(center: Vec3) -> bool {
    center.z < FALLEN_M
}
