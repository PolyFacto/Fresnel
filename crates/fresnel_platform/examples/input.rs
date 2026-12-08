//! Input demo: a marker moved by the keyboard or a gamepad, and marks left by mouse clicks or gamepad buttons,
//! through actions whose bindings change while the demo runs.
//!
//! The input schedule turns the actions into commands before each tick: the marker moves in the direction of the
//! `move` action, as the screen shows it, and each press of the `mark` action leaves a cross on the ground under
//! the cursor for two seconds, each press of `mark_marker` one under the marker. The simulation logs each mark it
//! receives, numbered: each press must log exactly one line, at any frame rate. The demo also logs the device the
//! player uses each time it changes.
//!
//! Run with `cargo run -p fresnel_platform --example input`, and with `--features dev` to play with a gamepad
//! (Xbox, PlayStation), plugged in before or during the run.
//!
//! | Keyboard and mouse | Gamepad | Does |
//! |---|---|---|
//! | W, A, S, D (Z, Q, S, D on a French keyboard), or the arrows after F1 | Left stick, or right stick after Select; directional pad | Moves the marker |
//! | Left click, or right click after F1 | | Leaves a mark under the cursor |
//! | | A / ✕, or B / ○ after Select | Leaves a mark under the marker |
//! | F1 | Select (View / Create) | Switches the bindings |
//! | F2 | Start (Menu / Options) | Switches the frame pacing: VSync, at most 30 FPS, at most 240 FPS |
//!
//! Try: tapping the mark buttons as fast as possible at 30 and at 240 FPS (one log line per press, never none or
//! two), holding a direction then switching the bindings (the marker stops: the other keys or stick now move it),
//! pushing a stick slightly (the marker moves slowly) or barely (it stays still), clicking outside the window then
//! back (no button stays stuck), unplugging and plugging a gamepad back while holding a direction.

use std::error::Error;
use std::num::NonZeroU32;

use fresnel_app::{App, AppSettings, FrameTime, InputCommands, Position, SimulationTime};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_core::math::{UVec2, Vec2, Vec3};
use fresnel_ecs::{Commands, Component, Entity, Query, Res, ResMut, Resource, With};
use fresnel_input::{
    Actions, AxisAction, Bindings, ButtonAction, ButtonAxis, ButtonInput, GamepadButton,
    GamepadStick, InputDevice, KeyCode, MouseButton,
};
use fresnel_jobs::JobSystem;
use fresnel_platform::{FramePacing, WindowSettings, WindowState};
use fresnel_render::{Camera, ClearColor, Color, DebugLines};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;

const MOVE: AxisAction = AxisAction::new("demo.move");
const MARK: ButtonAction = ButtonAction::new("demo.mark");
const MARK_MARKER: ButtonAction = ButtonAction::new("demo.mark_marker");
const SWITCH_BINDINGS: ButtonAction = ButtonAction::new("demo.switch_bindings");
const SWITCH_PACING: ButtonAction = ButtonAction::new("demo.switch_pacing");

/// Speed of the marker, in meters per second.
const MARKER_SPEED_M_PER_S: f32 = 4.0;
/// Meters from the origin to the edges of the arena, which the marker stays in.
const ARENA_HALF_SIZE_M: f32 = 8.0;
/// How long a mark stays, in ticks: two seconds at 60 Hz.
const MARK_LIFETIME_TICKS: u64 = 120;

/// Half the width of the marker's diamond, in meters.
const MARKER_HALF_SIZE_M: f32 = 0.4;
/// Height of the marker's post, in meters.
const MARKER_HEIGHT_M: f32 = 1.0;
/// Half the length of a mark's arms, in meters.
const MARK_HALF_SIZE_M: f32 = 0.3;

/// Background: a dark blue grey, linear.
const BACKGROUND: Color = Color::new(0.008, 0.01, 0.016);
const ARENA: Color = Color::new(0.15, 0.15, 0.18);
const MARKER: Color = Color::new(0.1, 0.8, 1.0);
const MARK_COLOR: Color = Color::new(1.0, 0.8, 0.0);

/// The frame pacings F2 goes through, in turn.
const PACINGS: [FramePacing; 3] = [
    FramePacing {
        is_vsync_enabled: true,
        max_frame_rate: None,
    },
    FramePacing {
        is_vsync_enabled: true,
        max_frame_rate: Some(NonZeroU32::new(30).expect("not zero")),
    },
    FramePacing {
        is_vsync_enabled: false,
        max_frame_rate: Some(NonZeroU32::new(240).expect("not zero")),
    },
];

/// The bindings F1 and Select go through, in turn, with their names.
const LAYOUTS: [(&str, Layout); 2] = [
    (
        "W A S D (Z Q S D in French) and left click; left stick and A / ✕",
        Layout {
            up: KeyCode::KeyW,
            down: KeyCode::KeyS,
            left: KeyCode::KeyA,
            right: KeyCode::KeyD,
            mark: MouseButton::Left,
            stick: GamepadStick::Left,
            mark_marker: GamepadButton::South,
        },
    ),
    (
        "arrows and right click; right stick and B / ○",
        Layout {
            up: KeyCode::ArrowUp,
            down: KeyCode::ArrowDown,
            left: KeyCode::ArrowLeft,
            right: KeyCode::ArrowRight,
            mark: MouseButton::Right,
            stick: GamepadStick::Right,
            mark_marker: GamepadButton::East,
        },
    ),
];

/// The directional pad, which moves the marker in every layout.
const DPAD: ButtonAxis = ButtonAxis {
    up: ButtonInput::Gamepad(GamepadButton::DPadUp),
    down: ButtonInput::Gamepad(GamepadButton::DPadDown),
    left: ButtonInput::Gamepad(GamepadButton::DPadLeft),
    right: ButtonInput::Gamepad(GamepadButton::DPadRight),
};

/// The buttons of the demo's actions that F1 and Select change.
struct Layout {
    up: KeyCode,
    down: KeyCode,
    left: KeyCode,
    right: KeyCode,
    mark: MouseButton,
    stick: GamepadStick,
    mark_marker: GamepadButton,
}

impl Layout {
    /// The demo's bindings with these buttons: the directional pad and the switches keep theirs.
    fn bindings(&self) -> Bindings {
        let key = ButtonInput::Key;
        let gamepad = ButtonInput::Gamepad;
        let mut bindings = Bindings::new();
        bindings.bind_axis(
            MOVE,
            ButtonAxis {
                up: key(self.up),
                down: key(self.down),
                left: key(self.left),
                right: key(self.right),
            },
        );
        bindings.bind_axis(MOVE, self.stick);
        bindings.bind_axis(MOVE, DPAD);
        bindings.bind_button(MARK, ButtonInput::Mouse(self.mark));
        bindings.bind_button(MARK_MARKER, gamepad(self.mark_marker));
        bindings.bind_button(SWITCH_BINDINGS, key(KeyCode::F1));
        bindings.bind_button(SWITCH_BINDINGS, gamepad(GamepadButton::Select));
        bindings.bind_button(SWITCH_PACING, key(KeyCode::F2));
        bindings.bind_button(SWITCH_PACING, gamepad(GamepadButton::Start));
        bindings
    }
}

/// What the player asks the simulation for.
enum PlayerCommand {
    /// Move the marker this tick, in this direction of the ground, of length 1 at most.
    Move(Vec2),
    /// Leave a mark at this point of the ground.
    Mark(Vec3),
    /// Leave a mark under the marker.
    MarkMarker,
}

/// The marker the player moves.
struct Marker;
impl Component for Marker {}

/// A mark left by a click, and the tick it goes away.
struct Mark {
    expires_tick: u64,
}
impl Component for Mark {}

/// Marks left since the start: numbers them in the log.
#[derive(Default)]
struct MarkCount(u64);
impl Resource for MarkCount {}

/// Which entries of [`LAYOUTS`] and [`PACINGS`] are in use, and the device the player used last.
#[derive(Default)]
struct DemoSettings {
    layout: usize,
    pacing: usize,
    device: InputDevice,
}
impl Resource for DemoSettings {}

/// Input schedule: turns the actions into the commands of the tick about to run.
fn send_commands(
    actions: Res<Actions>,
    window: Res<WindowState>,
    camera: Res<Camera>,
    mut player: ResMut<InputCommands<PlayerCommand>>,
) {
    let direction = actions.axis(MOVE);
    if direction != Vec2::ZERO {
        player.send(PlayerCommand::Move(screen_to_ground(&camera, direction)));
    }
    if actions.just_pressed(MARK) {
        let view = camera.view(UVec2::new(window.width(), window.height()));
        if let Some(point) = window
            .cursor_position()
            .and_then(|cursor| view.ground_point(cursor))
        {
            player.send(PlayerCommand::Mark(point));
        }
    }
    if actions.just_pressed(MARK_MARKER) {
        player.send(PlayerCommand::MarkMarker);
    }
}

/// The direction of the ground that goes along `direction` of the screen (x right, y up), with the same length.
fn screen_to_ground(camera: &Camera, direction: Vec2) -> Vec2 {
    let (yaw_sin, yaw_cos) = camera.angle.yaw.sin_cos();
    let right = Vec2::new(yaw_cos, -yaw_sin);
    let up = Vec2::new(yaw_sin, yaw_cos);
    right * direction.x + up * direction.y
}

/// Simulation: moves the marker as the commands say, within the arena.
fn move_marker(
    time: Res<SimulationTime>,
    player: Res<InputCommands<PlayerCommand>>,
    mut markers: Query<&mut Position, With<Marker>>,
) {
    let step_m = MARKER_SPEED_M_PER_S * time.step_secs();
    for command in player.current() {
        if let PlayerCommand::Move(direction) = command {
            for position in markers.iter_mut() {
                let moved = position.current.truncate() + *direction * step_m;
                let bounds = Vec2::splat(ARENA_HALF_SIZE_M);
                position.current = moved.clamp(-bounds, bounds).extend(0.0);
            }
        }
    }
}

/// Simulation: leaves a mark for each command, and logs it.
fn place_marks(
    time: Res<SimulationTime>,
    player: Res<InputCommands<PlayerCommand>>,
    markers: Query<&Position, With<Marker>>,
    mut count: ResMut<MarkCount>,
    mut commands: Commands,
) {
    for command in player.current() {
        match *command {
            PlayerCommand::Mark(point) => place_mark(point, time.tick(), &mut count, &mut commands),
            PlayerCommand::MarkMarker => {
                for marker in markers.iter() {
                    place_mark(marker.current, time.tick(), &mut count, &mut commands);
                }
            }
            PlayerCommand::Move(_) => {}
        }
    }
}

/// Leaves a mark at `point` during `tick`, and logs it, numbered.
fn place_mark(point: Vec3, tick: u64, count: &mut MarkCount, commands: &mut Commands<'_>) {
    count.0 += 1;
    info!(
        "mark {} at ({:.2}, {:.2}) m, tick {tick}",
        count.0, point.x, point.y
    );
    commands.spawn((
        Position::new(point),
        Mark {
            expires_tick: tick + MARK_LIFETIME_TICKS,
        },
    ));
}

/// Simulation: removes the marks whose time is up.
fn expire_marks(time: Res<SimulationTime>, marks: Query<(Entity, &Mark)>, mut commands: Commands) {
    for (entity, mark) in marks.iter() {
        if time.tick() >= mark.expires_tick {
            commands.despawn(entity);
        }
    }
}

/// Presentation: F1 or Select switches the bindings, F2 or Start the frame pacing; logs the device the player
/// uses when it changes.
fn switch_settings(
    mut actions: ResMut<Actions>,
    mut settings: ResMut<DemoSettings>,
    mut pacing: ResMut<FramePacing>,
) {
    if actions.just_pressed(SWITCH_BINDINGS) {
        settings.layout = (settings.layout + 1) % LAYOUTS.len();
        let (name, layout) = &LAYOUTS[settings.layout];
        actions.set_bindings(layout.bindings());
        info!("bindings: {name}");
    }
    if actions.just_pressed(SWITCH_PACING) {
        settings.pacing = (settings.pacing + 1) % PACINGS.len();
        *pacing = PACINGS[settings.pacing];
    }
    if actions.last_device() != settings.device {
        settings.device = actions.last_device();
        info!("device: {:?}", settings.device);
    }
}

/// Presentation: draws the arena, the marker where it stands between two ticks, and the marks.
fn draw(
    time: Res<FrameTime>,
    markers: Query<&Position, With<Marker>>,
    marks: Query<&Position, With<Mark>>,
    mut lines: ResMut<DebugLines>,
) {
    lines.clear();
    push_square(&mut lines, Vec3::ZERO, ARENA_HALF_SIZE_M, ARENA);
    for position in markers.iter() {
        let center = position.interpolated(time.interpolation());
        push_square(&mut lines, center, MARKER_HALF_SIZE_M, MARKER);
        lines.push(center, center + Vec3::Z * MARKER_HEIGHT_M, MARKER);
    }
    for position in marks.iter() {
        let center = position.current;
        for arm in [Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, -1.0, 0.0)] {
            let arm = arm * MARK_HALF_SIZE_M;
            lines.push(center - arm, center + arm, MARK_COLOR);
        }
    }
}

/// A square on the ground around `center`, `half_size` meters from its center to its sides.
fn push_square(lines: &mut DebugLines, center: Vec3, half_size: f32, color: Color) {
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    for (index, &(x, y)) in corners.iter().enumerate() {
        let (next_x, next_y) = corners[(index + 1) % corners.len()];
        lines.push(
            center + Vec3::new(x, y, 0.0) * half_size,
            center + Vec3::new(next_x, next_y, 0.0) * half_size,
            color,
        );
    }
}

fn add_systems(app: &mut App) {
    let (schedule, world) = app.input_mut();
    let stage = schedule.add_stage("demo.input");
    schedule.add_system(world, stage, "demo.send_commands", send_commands);

    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.simulation");
    schedule.add_system(world, stage, "demo.move_marker", move_marker);
    schedule.add_system(world, stage, "demo.place_marks", place_marks);
    schedule.add_system(world, stage, "demo.expire_marks", expire_marks);

    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.switch_settings", switch_settings);
    schedule.add_system(world, stage, "demo.draw", draw);
}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    app.add_input_stream::<PlayerCommand>();
    let (name, layout) = &LAYOUTS[0];
    fresnel_input::add_actions(&mut app, layout.bindings());
    let world = app.world_mut();
    world.insert_resource(ClearColor(BACKGROUND));
    world.insert_resource(DebugLines::new());
    world.insert_resource(MarkCount::default());
    world.insert_resource(DemoSettings::default());
    world.spawn((Marker, Position::new(Vec3::ZERO)));
    add_systems(&mut app);

    info!("bindings: {name}; F1 or Select switches them, F2 or Start switches the frame pacing");
    fresnel_platform::run(&mut app, &jobs, WindowSettings::new("Fresnel input demo"))?;
    Ok(())
}
