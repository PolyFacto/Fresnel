//! Actions of the Fresnel engine, bound to keys, mouse buttons and gamepads.
//!
//! The game reads actions, such as "jump" or "move", rather than keys and buttons: the same code
//! works with a keyboard and with a gamepad, and the bindings change without touching the game.
//! There are three kinds of actions:
//!
//! | Kind             | State                                       | Bound to          |
//! |------------------|---------------------------------------------|-------------------|
//! | [`ButtonAction`] | Pressed, just pressed, just released        | [`ButtonBinding`] |
//! | [`AxisAction`]   | A value from `-1.0` to `1.0`                | [`AxisBinding`]   |
//! | [`Axis2dAction`] | A vector no longer than `1.0`, `y` down     | [`Axis2dBinding`] |
//!
//! An [`Input`] holds the actions and their bindings. It is kept up to date from the
//! [`Event`](fresnel_platform::Event)s of the platform, and gives the [`ActionState`] of each
//! frame, for the presentation, and of each fixed tick, for the simulation.
//!
//! How to declare, bind and read actions is described in `docs/engine/procedures/input.md`.
//!
//! # Examples
//!
//! ```
//! use fresnel_input::Input;
//! use fresnel_platform::{Event, Key};
//!
//! let mut input = Input::new();
//! let jump = input.add_button("jump");
//! input.bind(jump, Key::Space);
//!
//! // Once per frame, with the events of the platform.
//! input.update(&[Event::KeyPressed { key: Key::Space, repeat: false }]);
//! // Once per fixed tick.
//! let tick = input.sample_tick();
//! assert!(tick.pressed(jump));
//! assert!(tick.just_pressed(jump));
//! ```

mod action;
mod binding;
mod devices;
mod input;
mod state;

pub use crate::action::{Action, Axis2dAction, AxisAction, ButtonAction};
pub use crate::binding::{Axis2dBinding, AxisBinding, AxisDirection, ButtonBinding, Stick};
pub use crate::input::Input;
pub use crate::state::{ActionState, ButtonState};
