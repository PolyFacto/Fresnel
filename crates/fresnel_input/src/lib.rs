//! Input of the Fresnel engine: the player's keyboard, mouse and gamepads as **actions** (`jump`, `move`),
//! through **bindings** that are data, which the game can change while it runs.
//!
//! Gameplay reads actions, never keys. The app's input schedule, run before each tick, reads them through the
//! [`Actions`] resource and sends the game's commands to the simulation, which never reads input itself
//! (ADR 0012). Presses are counted, not sampled: a press between two ticks reaches the next tick that runs, once,
//! at any frame rate.
//!
//! ```
//! use fresnel_app::{App, AppSettings, InputCommands};
//! use fresnel_core::math::Vec2;
//! use fresnel_ecs::{Res, ResMut};
//! use fresnel_input::{Actions, AxisAction, Bindings, ButtonAction, ButtonAxis, ButtonInput, KeyCode};
//!
//! const JUMP: ButtonAction = ButtonAction::new("player.jump");
//! const MOVE: AxisAction = AxisAction::new("player.move");
//!
//! /// The player's commands, consumed by the simulation.
//! enum Command { Jump, Move(Vec2) }
//!
//! /// Turns the actions into the commands of the tick about to run.
//! fn send_commands(actions: Res<Actions>, mut commands: ResMut<InputCommands<Command>>) {
//!     if actions.just_pressed(JUMP) {
//!         commands.send(Command::Jump);
//!     }
//!     commands.send(Command::Move(actions.axis(MOVE)));
//! }
//!
//! let key = ButtonInput::Key;
//! let mut bindings = Bindings::new();
//! bindings.bind_button(JUMP, key(KeyCode::Space));
//! bindings.bind_axis(MOVE, ButtonAxis {
//!     up: key(KeyCode::KeyW),
//!     down: key(KeyCode::KeyS),
//!     left: key(KeyCode::KeyA),
//!     right: key(KeyCode::KeyD),
//! });
//!
//! let mut app = App::new(AppSettings::new(42));
//! app.add_input_stream::<Command>();
//! fresnel_input::add_actions(&mut app, bindings);
//! let (schedule, world) = app.input_mut();
//! let stage = schedule.add_stage("gameplay.input");
//! schedule.add_system(world, stage, "gameplay.send_commands", send_commands);
//! ```
//!
//! `fresnel_platform` reports the keys and mouse buttons of its window to [`Actions`], and the gamepads in
//! development builds. Keys are physical (where they stand on the keyboard), so bindings made on one layout work
//! on every layout; gamepad buttons are named by their place too ([`GamepadButton::South`] is A on Xbox, ✕ on
//! PlayStation). [`Actions::cursor`] gives where the mouse's cursor is over the window.
//!
//! Design notes: `docs/architecture/input.md`.

#![forbid(unsafe_code)]

mod action;
mod actions;
mod binding;
mod button_state;
mod gamepad;

use fresnel_app::{ActionSnapshot, App, InputCommands, Phase};
use fresnel_ecs::World;

pub use action::{AxisAction, ButtonAction};
pub use actions::Actions;
pub use binding::{AxisInput, Bindings, ButtonAxis, ButtonInput};
pub use gamepad::{GamepadButton, GamepadKind, GamepadStick, InputDevice};
/// Mouse buttons, as [`ButtonInput::Mouse`] names them.
pub use winit::event::MouseButton;
/// Keys, by their place on the keyboard, as [`ButtonInput::Key`] names them.
pub use winit::keyboard::KeyCode;

/// Gives `app` the player's actions, as `bindings` make them: inserts the [`Actions`] resource, and makes each
/// phase of a frame see the presses and releases since its previous run. Called again, replaces the bindings.
///
/// Scripts read the actions too, by name: before each tick, their state is sent to the simulation as an
/// [`ActionSnapshot`] command (`InputCommands<ActionSnapshot>`), and before each frame's presentation it is
/// written to the `ActionSnapshot` resource.
pub fn add_actions(app: &mut App, bindings: Bindings) {
    if let Some(actions) = app.world_mut().resource_mut::<Actions>() {
        actions.set_bindings(bindings);
        return;
    }
    app.world_mut().insert_resource(Actions::new(bindings));
    app.world_mut().insert_resource(ActionSnapshot::default());
    app.add_input_stream::<ActionSnapshot>();
    app.add_phase_hook(begin_phase);
}

/// Makes the actions' reads see the presses and releases since the previous run of `phase`, and gives scripts
/// their state: a command to the next tick before the input schedule, the `ActionSnapshot` resource before the
/// presentation.
fn begin_phase(world: &mut World, phase: Phase) {
    let Some(actions) = world.resource_mut::<Actions>() else {
        return;
    };
    actions.begin_phase(phase);
    // Taken out while the actions are read, then put back.
    let mut snapshot = match phase {
        Phase::Input => ActionSnapshot::default(),
        Phase::Presentation => world
            .remove_resource::<ActionSnapshot>()
            .unwrap_or_default(),
    };
    if let Some(actions) = world.resource::<Actions>() {
        actions.snapshot(&mut snapshot);
    }
    match phase {
        Phase::Input => {
            if let Some(commands) = world.resource_mut::<InputCommands<ActionSnapshot>>() {
                commands.send(snapshot);
            }
        }
        Phase::Presentation => {
            world.insert_resource(snapshot);
        }
    }
}
