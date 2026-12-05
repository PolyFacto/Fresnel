//! The input of a game: its actions, their bindings, and their state each frame and each tick.

use fresnel_math::Vec2;
use fresnel_platform::Event;

use crate::action::ActionSets;
use crate::devices::{Devices, longest, strongest};
use crate::{Action, ActionState, Axis2dAction, AxisAction, ButtonAction, ButtonState};

/// The actions of a game, their bindings, and their state, kept up to date from the events of
/// the platform.
///
/// The game declares its actions once, binds each one to keys, mouse buttons or gamepad inputs,
/// and can change the bindings at any time. Every frame, it gives the events of the platform to
/// [`Input::update`], then reads the actions on two clocks:
///
/// - [`Input::frame`], once per frame, for the presentation: camera, interface;
/// - [`Input::sample_tick`], once per fixed tick, for the simulation. A press between two ticks
///   is never lost, even when several frames run between them.
///
/// Every keyboard, mouse and gamepad drives the same actions: one player per machine.
///
/// # Examples
///
/// ```
/// use fresnel_input::{Axis2dBinding, Input, Stick};
/// use fresnel_platform::{Event, GamepadButton, Key};
///
/// let mut input = Input::new();
/// let jump = input.add_button("jump");
/// input.bind(jump, Key::Space);
/// input.bind(jump, GamepadButton::South);
/// let movement = input.add_axis_2d("move");
/// input.bind(movement, Axis2dBinding::WASD);
/// input.bind(movement, Stick::Left);
///
/// input.update(&[Event::KeyPressed { key: Key::Space, repeat: false }]);
/// assert!(input.frame().just_pressed(jump));
/// let tick = input.sample_tick();
/// assert!(tick.just_pressed(jump));
/// assert_eq!(tick.axis_2d(movement).length(), 0.0);
/// ```
#[derive(Debug, Default)]
pub struct Input {
    actions: ActionSets,
    devices: Devices,
    /// The state of the current frame, kept from one update to the next. Between two updates,
    /// whether each button is held follows the bindings at once, while its presses and releases
    /// wait in `frame_edges`.
    frame: ActionState,
    /// The presses and releases of each button action since the last update.
    frame_edges: Vec<ButtonState>,
    /// The last sample of a tick.
    tick: ActionState,
    /// The presses and releases of each button action since the last sample of a tick.
    tick_edges: Vec<ButtonState>,
}

impl Input {
    /// An input with no actions.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares an action that is pressed or released, such as "jump", without bindings.
    ///
    /// # Panics
    ///
    /// Panics if an action of any kind is already named `name`.
    pub fn add_button(&mut self, name: &str) -> ButtonAction {
        let action = self.add(name);
        self.frame.buttons.push(ButtonState::default());
        self.frame_edges.push(ButtonState::default());
        self.tick.buttons.push(ButtonState::default());
        self.tick_edges.push(ButtonState::default());
        action
    }

    /// Declares an action with a value from `-1.0` to `1.0`, such as "zoom", without bindings.
    ///
    /// # Panics
    ///
    /// Panics if an action of any kind is already named `name`.
    pub fn add_axis(&mut self, name: &str) -> AxisAction {
        let action = self.add(name);
        self.frame.axes.push(0.0);
        self.tick.axes.push(0.0);
        action
    }

    /// Declares an action with a vector, such as "move", without bindings.
    ///
    /// # Panics
    ///
    /// Panics if an action of any kind is already named `name`.
    pub fn add_axis_2d(&mut self, name: &str) -> Axis2dAction {
        let action = self.add(name);
        self.frame.axes_2d.push(Vec2::ZERO);
        self.tick.axes_2d.push(Vec2::ZERO);
        action
    }

    /// Adds an action of any kind to its set.
    fn add<A: Action>(&mut self, name: &str) -> A {
        assert!(
            !self.actions.contains(name),
            "an action is already named {name:?}"
        );
        A::set_mut(&mut self.actions).add(name.to_owned())
    }

    /// The action of this kind named `name`, if there is one: to find the actions whose bindings
    /// the player saved, for example.
    #[must_use]
    pub fn find<A: Action>(&self, name: &str) -> Option<A> {
        A::set(&self.actions).find(name)
    }

    /// The name of an action.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    #[must_use]
    pub fn name<A: Action>(&self, action: A) -> &str {
        &A::set(&self.actions).names[action.index()]
    }

    /// The bindings of an action, in the order they were added.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    #[must_use]
    pub fn bindings<A: Action>(&self, action: A) -> &[A::Binding] {
        &A::set(&self.actions).bindings[action.index()]
    }

    /// Binds an action to an input, in addition to its other bindings. Binding it twice to the
    /// same input does nothing.
    ///
    /// The bindings can change while the game runs: an action held through a binding that is
    /// removed is released, and one bound to an input already held is pressed. Whether it is
    /// held changes at once; the press or the release shows in the next frame and the next tick.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    pub fn bind<A: Action>(&mut self, action: A, binding: impl Into<A::Binding>) {
        let binding = binding.into();
        let bindings = &mut A::set_mut(&mut self.actions).bindings[action.index()];
        if !bindings.contains(&binding) {
            bindings.push(binding);
            self.refresh();
        }
    }

    /// Removes one binding of an action. Returns whether the action had it.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    pub fn unbind<A: Action>(&mut self, action: A, binding: impl Into<A::Binding>) -> bool {
        let binding = binding.into();
        let bindings = &mut A::set_mut(&mut self.actions).bindings[action.index()];
        let Some(index) = bindings.iter().position(|known| *known == binding) else {
            return false;
        };
        bindings.remove(index);
        self.refresh();
        true
    }

    /// Removes every binding of an action.
    ///
    /// # Panics
    ///
    /// Panics if the action was declared by another input that has more actions.
    pub fn clear_bindings<A: Action>(&mut self, action: A) {
        A::set_mut(&mut self.actions).bindings[action.index()].clear();
        self.refresh();
    }

    /// Starts a new frame: applies the events of the platform received since the previous one.
    ///
    /// The events are applied one by one, so that a press and a release in the same frame are
    /// both seen. The presses and releases of the new frame are those since the previous update,
    /// changes of the bindings made in between included.
    pub fn update(&mut self, events: &[Event]) {
        fresnel_profile::zone!("input::update");
        for event in events {
            if self.devices.apply(event) {
                self.update_buttons();
            }
        }
        for (state, edges) in self.frame.buttons.iter_mut().zip(&mut self.frame_edges) {
            *state = edges.with_held(*state);
            *edges = ButtonState::default();
        }
        self.update_axes();
    }

    /// The state of the actions in the current frame, for the presentation. Its presses and
    /// releases are those since the previous frame.
    #[must_use]
    pub fn frame(&self) -> &ActionState {
        &self.frame
    }

    /// Samples the state of the actions for a fixed tick, for the simulation, once per tick.
    ///
    /// Its presses and releases are those since the previous sample, so that a press shorter
    /// than a tick is never lost: when no tick runs during a frame, they wait for the next one,
    /// and when several ticks run during a frame, only the first sees them. Whether a button is
    /// held and the value of the axes are those of the current frame.
    pub fn sample_tick(&mut self) -> &ActionState {
        fresnel_profile::zone!("input::sample_tick");
        let held = self.frame.buttons.iter();
        for ((tick, edges), held) in self
            .tick
            .buttons
            .iter_mut()
            .zip(&mut self.tick_edges)
            .zip(held)
        {
            *tick = edges.with_held(*held);
            *edges = ButtonState::default();
        }
        self.tick.axes.copy_from_slice(&self.frame.axes);
        self.tick.axes_2d.copy_from_slice(&self.frame.axes_2d);
        &self.tick
    }

    /// The state of the actions in the last sample of a tick, as [`Input::sample_tick`] returned
    /// it, for the simulation to read it again without sampling.
    #[must_use]
    pub fn tick(&self) -> &ActionState {
        &self.tick
    }

    /// Updates every action from the state of the devices, after the bindings changed.
    fn refresh(&mut self) {
        self.update_buttons();
        self.update_axes();
    }

    /// Records the presses and releases of the button actions, from the state of the devices.
    fn update_buttons(&mut self) {
        let bindings = &self.actions.buttons.bindings;
        let edges = self.frame_edges.iter_mut().zip(&mut self.tick_edges);
        let states = self.frame.buttons.iter_mut().zip(edges);
        for (bindings, (state, (frame_edges, tick_edges))) in bindings.iter().zip(states) {
            let was_held = state.pressed();
            let held = bindings
                .iter()
                .any(|binding| self.devices.is_held(*binding, was_held));
            if held != was_held {
                state.set_pressed(held);
                frame_edges.record(held);
                tick_edges.record(held);
            }
        }
    }

    /// Computes the value of the axis actions, from the state of the devices. When an action has
    /// several bindings, the one pushed furthest wins.
    fn update_axes(&mut self) {
        let devices = &self.devices;
        for (bindings, value) in self.actions.axes.bindings.iter().zip(&mut self.frame.axes) {
            *value = bindings
                .iter()
                .map(|binding| devices.axis(*binding))
                .fold(0.0, strongest);
        }
        let axes_2d = &self.actions.axes_2d.bindings;
        for (bindings, value) in axes_2d.iter().zip(&mut self.frame.axes_2d) {
            *value = bindings
                .iter()
                .map(|binding| devices.axis_2d(*binding))
                .fold(Vec2::ZERO, longest);
        }
    }
}
