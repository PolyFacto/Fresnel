//! The walker: the test model, walked by the player through the nave (W A S D, Z Q S D, the arrows, the left
//! stick), firing orbs (Space or the gamepad's South button where it faces, the left mouse button towards the
//! cursor), the camera following it. While measuring, an autopilot walks it round the nave and fires instead.

use fresnel_app::{FrameTime, InputCommands, Position, SimulationTime};
use fresnel_assets::Handle;
use fresnel_assets::PackedSprite;
use fresnel_core::math::{UVec2, Vec2};
use fresnel_ecs::{Component, Query, Res, ResMut, Resource, With, World};
use fresnel_input::{
    Actions, AxisAction, Bindings, ButtonAction, ButtonAxis, ButtonInput, GamepadButton,
    GamepadStick, KeyCode, MouseButton,
};
use fresnel_platform::WindowState;
use fresnel_render::{AnimatedSprite, Camera};

use crate::nave::{self, Nave, PILLAR_RADIUS_M};

/// The test model's animations.
const WALK: &str = "walk";
const IDLE: &str = "idle";
/// Walking speed of the model, in meters per second: a brisk walk.
const WALK_SPEED_M_PER_S: f32 = 2.0;
/// Meters from the model's axis its body takes: what keeps it out of the pillars.
const BODY_RADIUS_M: f32 = 0.25;
/// Seconds between two orbs, at the fastest.
const FIRE_COOLDOWN_SECS: f32 = 0.25;

/// The autopilot's round: the ground points it walks to in turn, round the nave's pillars, and how many ticks
/// between its orbs.
const ROUND: [Vec2; 4] = [
    Vec2::new(0.0, 2.0),
    Vec2::new(-1.5, 22.0),
    Vec2::new(1.5, 22.0),
    Vec2::new(0.0, 2.0),
];
/// Seconds the autopilot takes to walk its round once.
pub fn round_secs() -> f32 {
    let meters: f32 = ROUND
        .iter()
        .zip(ROUND.iter().cycle().skip(1))
        .map(|(from, to)| from.distance(*to))
        .sum();
    meters / WALK_SPEED_M_PER_S
}

/// Meters from a point of the round at which the autopilot heads to the next.
const ROUND_REACHED_M: f32 = 0.3;
/// Ticks between the autopilot's orbs: two a second at 60 ticks a second.
const AUTOPILOT_FIRE_TICKS: u64 = 30;

const MOVE: AxisAction = AxisAction::new("demo.move");
const FIRE_AHEAD: ButtonAction = ButtonAction::new("demo.fire_ahead");
const FIRE_AT_CURSOR: ButtonAction = ButtonAction::new("demo.fire_at_cursor");

/// What the player asks the simulation for.
pub enum PlayerCommand {
    /// Walk this tick, in this direction of the ground, of length 1 at most.
    Walk(Vec2),
    /// Fire an orb towards this point of the ground, or where the walker faces.
    Fire(Option<Vec2>),
}

/// The model the player walks: where it faces, and the ticks before it may fire again.
pub struct Walker {
    pub facing: Vec2,
    cooldown_ticks: u64,
}
impl Component for Walker {}

/// How far the walker went during the last tick, along the ground, in meters: zero while it stands.
#[derive(Default)]
pub struct Stride(Vec2);
impl Component for Stride {}

/// Whether the autopilot walks the walker, and the point of its round it heads to.
#[derive(Default)]
pub struct Autopilot {
    pub is_flying: bool,
    next: usize,
}
impl Resource for Autopilot {}

/// The orbs the walker fires this tick, from the simulation to the orbs' system: the points they leave from and
/// their directions along the ground.
#[derive(Default)]
pub struct Shots(pub Vec<(Vec2, Vec2)>);
impl Resource for Shots {}

/// Binds the keys: the movement on W A S D (Z Q S D in French), the arrows, the left stick and the directional
/// pad; firing on Space, the gamepad's South button and its right trigger, and the left mouse button.
pub fn bind(bindings: &mut Bindings) {
    let key = ButtonInput::Key;
    let gamepad = ButtonInput::Gamepad;
    for (up, down, left, right) in [
        (KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD),
        (
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
        ),
    ] {
        bindings.bind_axis(
            MOVE,
            ButtonAxis {
                up: key(up),
                down: key(down),
                left: key(left),
                right: key(right),
            },
        );
    }
    bindings.bind_axis(MOVE, GamepadStick::Left);
    bindings.bind_axis(
        MOVE,
        ButtonAxis {
            up: gamepad(GamepadButton::DPadUp),
            down: gamepad(GamepadButton::DPadDown),
            left: gamepad(GamepadButton::DPadLeft),
            right: gamepad(GamepadButton::DPadRight),
        },
    );
    bindings.bind_button(FIRE_AHEAD, key(KeyCode::Space));
    bindings.bind_button(FIRE_AHEAD, gamepad(GamepadButton::South));
    bindings.bind_button(FIRE_AHEAD, gamepad(GamepadButton::RightTrigger));
    bindings.bind_button(FIRE_AT_CURSOR, ButtonInput::Mouse(MouseButton::Left));
}

/// Spawns the walker at the nave's entrance, facing along it, playing `model`'s idle animation; inserts the
/// autopilot, flying if `is_flying`, and the shots.
pub fn spawn(world: &mut World, model: Handle<PackedSprite>, is_flying: bool) {
    let facing = Vec2::Y;
    let mut sprite = AnimatedSprite::new(model, IDLE);
    sprite.face(facing);
    world.spawn((
        Walker {
            facing,
            cooldown_ticks: 0,
        },
        Stride::default(),
        Position::new(nave::entrance()),
        sprite,
    ));
    world.insert_resource(Autopilot { is_flying, next: 0 });
    world.insert_resource(Shots::default());
}

/// Input schedule: turns the direction held into the walk of the tick about to run, as the screen shows it, and
/// the fire buttons into orbs.
pub fn send_commands(
    actions: Res<Actions>,
    camera: Res<Camera>,
    window: Res<WindowState>,
    mut player: ResMut<InputCommands<PlayerCommand>>,
) {
    let direction = actions.axis(MOVE);
    if direction != Vec2::ZERO {
        player.send(PlayerCommand::Walk(
            camera.angle.ground_direction(direction),
        ));
    }
    if actions.is_pressed(FIRE_AHEAD) {
        player.send(PlayerCommand::Fire(None));
    }
    if actions.is_pressed(FIRE_AT_CURSOR) {
        let view = camera.view(UVec2::new(window.width(), window.height()));
        let target = window
            .cursor_position()
            .and_then(|cursor| view.ground_point(cursor))
            .map(|ground| ground.truncate());
        player.send(PlayerCommand::Fire(target));
    }
}

/// What the walker is asked to do this tick: by the player's commands, or by the autopilot.
struct Orders {
    stride: Vec2,
    fire: Option<Option<Vec2>>,
}

/// The player's orders of the tick.
fn player_orders(player: &InputCommands<PlayerCommand>, step_m: f32) -> Orders {
    let mut orders = Orders {
        stride: Vec2::ZERO,
        fire: None,
    };
    for command in player.current() {
        match command {
            PlayerCommand::Walk(direction) => orders.stride += *direction * step_m,
            PlayerCommand::Fire(target) => orders.fire = Some(*target),
        }
    }
    orders
}

/// The autopilot's orders of the tick, for a walker at `at`: towards the next point of its round, firing ahead
/// every [`AUTOPILOT_FIRE_TICKS`].
fn autopilot_orders(autopilot: &mut Autopilot, at: Vec2, tick: u64, step_m: f32) -> Orders {
    let mut towards = ROUND[autopilot.next] - at;
    if towards.length() < ROUND_REACHED_M {
        autopilot.next = (autopilot.next + 1) % ROUND.len();
        towards = ROUND[autopilot.next] - at;
    }
    Orders {
        stride: towards.normalize_or_zero() * step_m,
        fire: tick.is_multiple_of(AUTOPILOT_FIRE_TICKS).then_some(None),
    }
}

/// Simulation: walks the walker as it is ordered, within the nave and out of the pillars, records its stride and
/// where it faces, and fires its orbs into the [`Shots`].
pub fn walk(
    time: Res<SimulationTime>,
    player: Res<InputCommands<PlayerCommand>>,
    nave: Res<Nave>,
    mut autopilot: ResMut<Autopilot>,
    mut shots: ResMut<Shots>,
    mut walkers: Query<(&mut Position, &mut Stride, &mut Walker)>,
) {
    let step_m = WALK_SPEED_M_PER_S * time.step_secs();
    let cooldown_ticks = (FIRE_COOLDOWN_SECS / time.step_secs()).ceil() as u64;
    shots.0.clear();
    for (position, stride, walker) in walkers.iter_mut() {
        let at = position.current.truncate();
        let orders = if autopilot.is_flying {
            autopilot_orders(&mut autopilot, at, time.tick(), step_m)
        } else {
            player_orders(&player, step_m)
        };
        let mut walked = (at + orders.stride).clamp(nave.low, nave.high);
        if let Some(pillar) = nave.pillar_near(walked, BODY_RADIUS_M) {
            // Pushed back to the pillar's edge, it slides round it.
            walked =
                pillar + (walked - pillar).normalize_or_zero() * (PILLAR_RADIUS_M + BODY_RADIUS_M);
        }
        stride.0 = walked - at;
        if stride.0 != Vec2::ZERO {
            walker.facing = stride.0.normalize();
        }
        position.current = walked.extend(0.0);
        walker.cooldown_ticks = walker.cooldown_ticks.saturating_sub(1);
        let Some(target) = orders.fire else {
            continue;
        };
        if walker.cooldown_ticks > 0 {
            continue;
        }
        let direction = target
            .map(|target| (target - walked).normalize_or_zero())
            .filter(|direction| *direction != Vec2::ZERO)
            .unwrap_or(walker.facing);
        walker.facing = direction;
        walker.cooldown_ticks = cooldown_ticks;
        shots.0.push((walked, direction));
    }
}

/// Presentation: the walker walks while it moves and stands idle otherwise, facing where it goes or fires.
pub fn show_walker(mut walkers: Query<(&Walker, &Stride, &mut AnimatedSprite)>) {
    for (walker, stride, sprite) in walkers.iter_mut() {
        sprite.play(if stride.0 == Vec2::ZERO { IDLE } else { WALK });
        sprite.face(walker.facing);
    }
}

/// Presentation: the camera follows the walker where it is drawn.
pub fn follow_walker(
    time: Res<FrameTime>,
    walkers: Query<&Position, With<Walker>>,
    mut camera: ResMut<Camera>,
) {
    if let Some(position) = walkers.iter().next() {
        camera.target = position.interpolated(time.interpolation());
    }
}
