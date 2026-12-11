//! The player's actions: what the held buttons make of them through the bindings.

use fresnel_app::{ActionSnapshot, ButtonSnapshot, Phase};
use fresnel_core::math::Vec2;
use fresnel_ecs::Resource;

use crate::action::{AxisAction, ButtonAction};
use crate::binding::{AxisInput, Bindings, ButtonInput};
use crate::button_state::ButtonState;
use crate::gamepad::{GamepadStick, InputDevice};

/// The player's actions, a resource: whether each button action is pressed, was just pressed or just released,
/// and the direction of each axis action, as the [`Bindings`] make them of the player's buttons.
///
/// Systems read it with `Res<Actions>`; the same call answers right wherever it is made:
///
/// - in the app's **input schedule**, which runs before each tick and turns actions into commands, a press or a
///   release is seen by the next tick that runs, and by that tick only: a tap between two ticks is never lost,
///   nor seen twice, at any frame rate;
/// - in the **presentation**, which runs once per frame (menus, effects), it is seen by the next frame, once.
///
/// The simulation never reads it: it receives the commands the input schedule sends it.
///
/// It also knows where the mouse's cursor is ([`cursor`](Self::cursor)), which the presentation and the input
/// schedule read alike.
///
/// The platform layer reports the buttons ([`press`](Self::press), [`release`](Self::release)), the sticks
/// ([`set_stick`](Self::set_stick)), the cursor ([`set_cursor`](Self::set_cursor)) and the device the player uses
/// ([`set_last_device`](Self::set_last_device)); a game may too, for virtual buttons or tests.
#[derive(Clone, Debug)]
pub struct Actions {
    bindings: Bindings,
    /// The buttons held, in the order pressed.
    held: Vec<ButtonInput>,
    /// The direction of each gamepad stick, by [`GamepadStick::index`].
    sticks: [Vec2; GamepadStick::COUNT],
    cursor: Option<Vec2>,
    last_device: InputDevice,
    /// One per button action of the bindings, in the order first bound.
    buttons: Vec<ButtonState>,
    /// For each button binding, the index in `buttons` of its action's state.
    binding_states: Vec<usize>,
    /// The phase whose presses and releases the reads see.
    phase: Phase,
}

impl Resource for Actions {}

impl Actions {
    /// The actions `bindings` make, with no button held.
    #[must_use]
    pub fn new(bindings: Bindings) -> Self {
        let mut actions = Self {
            bindings: Bindings::new(),
            held: Vec::new(),
            sticks: [Vec2::ZERO; GamepadStick::COUNT],
            cursor: None,
            last_device: InputDevice::default(),
            buttons: Vec::new(),
            binding_states: Vec::new(),
            phase: Phase::Presentation,
        };
        actions.set_bindings(bindings);
        actions
    }

    /// The bindings in use.
    #[must_use]
    pub fn bindings(&self) -> &Bindings {
        &self.bindings
    }

    /// Replaces the bindings, while the game runs: a settings menu, a player's choice.
    ///
    /// The buttons held stay held, and make the actions the new bindings give them; presses and releases not
    /// seen yet are dropped.
    pub fn set_bindings(&mut self, bindings: Bindings) {
        self.buttons.clear();
        self.binding_states.clear();
        for &(action, input) in bindings.buttons() {
            let state = self.state_index(action).unwrap_or_else(|| {
                self.buttons.push(ButtonState::new(action));
                self.buttons.len() - 1
            });
            // Holding a button through the change is not a new press.
            if self.held.contains(&input) {
                self.buttons[state].hold();
            }
            self.binding_states.push(state);
        }
        self.bindings = bindings;
    }

    /// Whether `action` is held: one of its buttons at least is down.
    #[must_use]
    pub fn is_pressed(&self, action: ButtonAction) -> bool {
        self.state(action).is_some_and(ButtonState::is_pressed)
    }

    /// Whether `action` was pressed since the previous tick (in the input schedule) or the previous frame (in
    /// the presentation). A press and a release in that time count both: the action was just pressed, and just
    /// released.
    #[must_use]
    pub fn just_pressed(&self, action: ButtonAction) -> bool {
        self.state(action)
            .is_some_and(|state| state.was_pressed(self.phase))
    }

    /// Whether `action` was released since the previous tick (in the input schedule) or the previous frame (in
    /// the presentation).
    #[must_use]
    pub fn just_released(&self, action: ButtonAction) -> bool {
        self.state(action)
            .is_some_and(|state| state.was_released(self.phase))
    }

    /// The direction of `action`, x going right and y up, of length 1 at most: zero when none of its buttons
    /// is held and its sticks are centered.
    #[must_use]
    pub fn axis(&self, action: AxisAction) -> Vec2 {
        self.bindings
            .axis_inputs(action)
            .map(|input| match input {
                AxisInput::Buttons(buttons) => {
                    buttons.direction(|button| self.held.contains(&button))
                }
                AxisInput::Stick(stick) => self.sticks[stick.index()],
            })
            .sum::<Vec2>()
            .clamp_length_max(1.0)
    }

    /// Writes the state of every action to `snapshot`, as the running phase sees it: what scripts read, by the
    /// actions' names. Button actions first, in the order first bound, then axis actions.
    pub fn snapshot(&self, snapshot: &mut ActionSnapshot) {
        snapshot.clear();
        for state in &self.buttons {
            snapshot.push_button(ButtonSnapshot {
                name: state.action().name(),
                is_pressed: state.is_pressed(),
                just_pressed: state.was_pressed(self.phase),
                just_released: state.was_released(self.phase),
            });
        }
        for action in self.bindings.axis_actions() {
            snapshot.push_axis(action.name(), self.axis(action));
        }
    }

    /// Where the mouse's cursor is over the window's drawable area, in physical pixels from its top-left corner,
    /// y going down: what `fresnel_render`'s `CameraView` converts to the world. `None` while the cursor is
    /// outside the window, or has not moved over it since it opened.
    ///
    /// The same in the input schedule and in the presentation: where the cursor was when the frame began.
    #[must_use]
    pub fn cursor(&self) -> Option<Vec2> {
        self.cursor
    }

    /// The device the player used last, as the platform reports it: the game shows the glyphs of its buttons.
    /// The keyboard and the mouse until a gamepad is used.
    #[must_use]
    pub fn last_device(&self) -> InputDevice {
        self.last_device
    }

    /// `input` went down. A button already held (a key repeating) changes nothing.
    pub fn press(&mut self, input: ButtonInput) {
        if self.held.contains(&input) {
            return;
        }
        self.held.push(input);
        self.update_bound_states(input, ButtonState::press);
    }

    /// `input` went up. A button that was not held changes nothing.
    pub fn release(&mut self, input: ButtonInput) {
        let Some(index) = self.held.iter().position(|&held| held == input) else {
            return;
        };
        self.held.remove(index);
        self.update_bound_states(input, ButtonState::release);
    }

    /// `stick` points to `direction`, x going right and y up, of length 1 at most: the platform has already
    /// ignored the stick's dead zone, where a stick at rest drifts.
    pub fn set_stick(&mut self, stick: GamepadStick, direction: Vec2) {
        self.sticks[stick.index()] = direction;
    }

    /// The cursor moved to `cursor`, in physical pixels from the top-left corner of the window's drawable area,
    /// y going down, or left the window (`None`).
    pub fn set_cursor(&mut self, cursor: Option<Vec2>) {
        self.cursor = cursor;
    }

    /// The player used `device`: reported by the platform when a button of it is pressed, a stick pushed, or the
    /// mouse moved.
    pub fn set_last_device(&mut self, device: InputDevice) {
        self.last_device = device;
    }

    /// Releases every button held and centers the sticks: the window lost the focus, and will not hear them go
    /// up.
    pub fn release_all(&mut self) {
        self.release_where(|_| true);
    }

    /// Releases every gamepad button held and centers the sticks: a gamepad was disconnected. Gamepads all make
    /// the same player's actions, so the others' are released too.
    pub fn release_gamepads(&mut self) {
        self.release_where(|input| matches!(input, ButtonInput::Gamepad(_)));
    }

    /// Starts a run of `phase`: reads see the presses and releases since its previous run began.
    pub(crate) fn begin_phase(&mut self, phase: Phase) {
        self.phase = phase;
        for state in &mut self.buttons {
            state.begin(phase);
        }
    }

    /// Releases the buttons held for which `is_released` is true, in the reverse order pressed, and centers the
    /// sticks.
    fn release_where(&mut self, is_released: impl Fn(ButtonInput) -> bool) {
        for index in (0..self.held.len()).rev() {
            let input = self.held[index];
            if is_released(input) {
                self.release(input);
            }
        }
        self.sticks = [Vec2::ZERO; GamepadStick::COUNT];
    }

    fn state(&self, action: ButtonAction) -> Option<&ButtonState> {
        self.state_index(action).map(|index| &self.buttons[index])
    }

    fn state_index(&self, action: ButtonAction) -> Option<usize> {
        self.buttons
            .iter()
            .position(|state| state.action() == action)
    }

    /// Applies `update` to the state of each action `input` is bound to, once per binding.
    fn update_bound_states(&mut self, input: ButtonInput, update: fn(&mut ButtonState)) {
        let bound = self.bindings.buttons().iter().zip(&self.binding_states);
        for (_, &state) in bound.filter(|((_, bound), _)| *bound == input) {
            update(&mut self.buttons[state]);
        }
    }
}

#[cfg(test)]
mod tests {
    use winit::event::MouseButton;
    use winit::keyboard::KeyCode;

    use super::*;
    use crate::binding::ButtonAxis;
    use crate::gamepad::{GamepadButton, GamepadKind};

    const JUMP: ButtonAction = ButtonAction::new("test.jump");
    const FIRE: ButtonAction = ButtonAction::new("test.fire");
    const MOVE: AxisAction = AxisAction::new("test.move");
    const SPACE: ButtonInput = ButtonInput::Key(KeyCode::Space);
    const LEFT_CLICK: ButtonInput = ButtonInput::Mouse(MouseButton::Left);
    const KEY_W: ButtonInput = ButtonInput::Key(KeyCode::KeyW);
    const KEY_D: ButtonInput = ButtonInput::Key(KeyCode::KeyD);
    const ARROW_UP: ButtonInput = ButtonInput::Key(KeyCode::ArrowUp);
    const GAMEPAD_SOUTH: ButtonInput = ButtonInput::Gamepad(GamepadButton::South);

    /// Jump on Space, the left button and the gamepad's South button, fire on the left button, move on W, A, S,
    /// D, on the arrows and on the left stick.
    fn bindings() -> Bindings {
        let key = ButtonInput::Key;
        let mut bindings = Bindings::new();
        bindings.bind_button(JUMP, SPACE);
        bindings.bind_button(JUMP, LEFT_CLICK);
        bindings.bind_button(JUMP, GAMEPAD_SOUTH);
        bindings.bind_button(FIRE, LEFT_CLICK);
        bindings.bind_axis(
            MOVE,
            ButtonAxis {
                up: KEY_W,
                down: key(KeyCode::KeyS),
                left: key(KeyCode::KeyA),
                right: KEY_D,
            },
        );
        bindings.bind_axis(
            MOVE,
            ButtonAxis {
                up: ARROW_UP,
                down: key(KeyCode::ArrowDown),
                left: key(KeyCode::ArrowLeft),
                right: key(KeyCode::ArrowRight),
            },
        );
        bindings.bind_axis(MOVE, GamepadStick::Left);
        bindings
    }

    /// Whether `action` is held, was just pressed, was just released, as the tick about to run sees it.
    fn next_tick_sees(actions: &mut Actions, action: ButtonAction) -> (bool, bool, bool) {
        actions.begin_phase(Phase::Input);
        (
            actions.is_pressed(action),
            actions.just_pressed(action),
            actions.just_released(action),
        )
    }

    const IDLE: (bool, bool, bool) = (false, false, false);
    const JUST_PRESSED: (bool, bool, bool) = (true, true, false);
    const HELD: (bool, bool, bool) = (true, false, false);
    const JUST_RELEASED: (bool, bool, bool) = (false, false, true);

    #[test]
    fn a_held_button_is_pressed_then_held_then_released() {
        let mut actions = Actions::new(bindings());
        assert_eq!(next_tick_sees(&mut actions, JUMP), IDLE);
        actions.press(SPACE);
        assert_eq!(next_tick_sees(&mut actions, JUMP), JUST_PRESSED);
        assert_eq!(next_tick_sees(&mut actions, JUMP), HELD);
        actions.release(SPACE);
        assert_eq!(next_tick_sees(&mut actions, JUMP), JUST_RELEASED);
        assert_eq!(next_tick_sees(&mut actions, JUMP), IDLE);
    }

    #[test]
    fn a_tap_between_two_ticks_is_seen_by_the_next_tick_only() {
        let mut actions = Actions::new(bindings());
        actions.press(SPACE);
        actions.release(SPACE);
        assert_eq!(next_tick_sees(&mut actions, JUMP), (false, true, true));
        assert_eq!(next_tick_sees(&mut actions, JUMP), IDLE);
    }

    #[test]
    fn the_input_schedule_and_the_presentation_each_see_a_press_once() {
        let mut actions = Actions::new(bindings());
        actions.press(SPACE);
        actions.begin_phase(Phase::Input);
        assert!(actions.just_pressed(JUMP));
        actions.begin_phase(Phase::Input);
        assert!(!actions.just_pressed(JUMP));
        actions.begin_phase(Phase::Presentation);
        assert!(actions.just_pressed(JUMP));
        actions.begin_phase(Phase::Presentation);
        assert!(!actions.just_pressed(JUMP));
    }

    #[test]
    fn a_repeating_key_is_not_a_new_press() {
        let mut actions = Actions::new(bindings());
        actions.press(SPACE);
        next_tick_sees(&mut actions, JUMP);
        actions.press(SPACE);
        assert_eq!(next_tick_sees(&mut actions, JUMP), HELD);
    }

    #[test]
    fn an_action_is_held_while_any_of_its_buttons_is() {
        let mut actions = Actions::new(bindings());
        actions.press(SPACE);
        next_tick_sees(&mut actions, JUMP);
        actions.press(LEFT_CLICK);
        assert_eq!(next_tick_sees(&mut actions, JUMP), HELD);
        actions.release(SPACE);
        assert_eq!(next_tick_sees(&mut actions, JUMP), HELD);
        actions.release(LEFT_CLICK);
        assert_eq!(next_tick_sees(&mut actions, JUMP), JUST_RELEASED);
    }

    #[test]
    fn a_button_bound_to_two_actions_presses_both() {
        let mut actions = Actions::new(bindings());
        actions.press(LEFT_CLICK);
        actions.begin_phase(Phase::Input);
        assert!(actions.just_pressed(JUMP));
        assert!(actions.just_pressed(FIRE));
    }

    #[test]
    fn releasing_a_button_not_held_changes_nothing() {
        let mut actions = Actions::new(bindings());
        actions.release(SPACE);
        assert_eq!(next_tick_sees(&mut actions, JUMP), IDLE);
    }

    #[test]
    fn release_all_releases_every_held_action() {
        let mut actions = Actions::new(bindings());
        actions.press(SPACE);
        actions.press(GAMEPAD_SOUTH);
        actions.press(KEY_W);
        next_tick_sees(&mut actions, JUMP);
        actions.release_all();
        assert_eq!(next_tick_sees(&mut actions, JUMP), JUST_RELEASED);
        assert_eq!(actions.axis(MOVE), Vec2::ZERO);
    }

    #[test]
    fn release_all_centers_the_sticks() {
        let mut actions = Actions::new(bindings());
        actions.set_stick(GamepadStick::Left, Vec2::X);
        actions.release_all();
        assert_eq!(actions.axis(MOVE), Vec2::ZERO);
    }

    #[test]
    fn a_gamepad_button_presses_its_actions_like_any_button() {
        let mut actions = Actions::new(bindings());
        actions.press(GAMEPAD_SOUTH);
        assert_eq!(next_tick_sees(&mut actions, JUMP), JUST_PRESSED);
        actions.release(GAMEPAD_SOUTH);
        assert_eq!(next_tick_sees(&mut actions, JUMP), JUST_RELEASED);
    }

    #[test]
    fn release_gamepads_keeps_the_keyboard_and_mouse_held() {
        let mut actions = Actions::new(bindings());
        actions.press(GAMEPAD_SOUTH);
        actions.press(KEY_W);
        actions.set_stick(GamepadStick::Left, Vec2::X);
        actions.release_gamepads();
        assert!(!actions.held.contains(&GAMEPAD_SOUTH));
        assert_eq!(actions.axis(MOVE), Vec2::Y);
    }

    #[test]
    fn a_stick_gives_its_direction_to_the_axis() {
        let mut actions = Actions::new(bindings());
        let half_right = Vec2::new(0.5, 0.0);
        actions.set_stick(GamepadStick::Left, half_right);
        assert_eq!(actions.axis(MOVE), half_right);
        actions.set_stick(GamepadStick::Left, Vec2::ZERO);
        assert_eq!(actions.axis(MOVE), Vec2::ZERO);
    }

    #[test]
    fn a_stick_and_buttons_add_up_within_a_length_of_one() {
        let mut actions = Actions::new(bindings());
        actions.press(KEY_W);
        actions.set_stick(GamepadStick::Left, Vec2::X);
        assert!((actions.axis(MOVE).length() - 1.0).abs() < f32::EPSILON);
        assert!(actions.axis(MOVE).x > 0.0 && actions.axis(MOVE).y > 0.0);
    }

    #[test]
    fn an_unbound_stick_moves_no_axis() {
        let mut actions = Actions::new(bindings());
        actions.set_stick(GamepadStick::Right, Vec2::X);
        assert_eq!(actions.axis(MOVE), Vec2::ZERO);
    }

    #[test]
    fn the_last_device_is_the_keyboard_until_the_platform_reports_another() {
        let mut actions = Actions::new(bindings());
        assert_eq!(actions.last_device(), InputDevice::KeyboardMouse);
        let gamepad = InputDevice::Gamepad(GamepadKind::PlayStation);
        actions.set_last_device(gamepad);
        assert_eq!(actions.last_device(), gamepad);
    }

    #[test]
    fn the_cursor_is_unknown_until_the_platform_reports_it() {
        let mut actions = Actions::new(bindings());
        assert_eq!(actions.cursor(), None);
        let cursor = Vec2::new(12.5, 40.0);
        actions.set_cursor(Some(cursor));
        assert_eq!(actions.cursor(), Some(cursor));
        actions.set_cursor(None);
        assert_eq!(actions.cursor(), None);
    }

    #[test]
    fn rebinding_keeps_held_buttons_held_without_a_new_press() {
        let mut actions = Actions::new(bindings());
        actions.press(SPACE);
        actions.set_bindings(bindings());
        assert_eq!(next_tick_sees(&mut actions, JUMP), HELD);
    }

    #[test]
    fn rebound_actions_follow_their_new_buttons() {
        let key_j = ButtonInput::Key(KeyCode::KeyJ);
        let mut rebound = Bindings::new();
        rebound.bind_button(JUMP, key_j);
        let mut actions = Actions::new(bindings());
        actions.press(SPACE);
        actions.set_bindings(rebound.clone());
        assert_eq!(actions.bindings(), &rebound);
        assert_eq!(next_tick_sees(&mut actions, JUMP), IDLE);
        actions.press(key_j);
        assert_eq!(next_tick_sees(&mut actions, JUMP), JUST_PRESSED);
        assert!(!actions.is_pressed(FIRE));
    }

    #[test]
    fn axis_follows_the_held_buttons_within_a_length_of_one() {
        let mut actions = Actions::new(bindings());
        assert_eq!(actions.axis(MOVE), Vec2::ZERO);
        actions.press(KEY_W);
        assert_eq!(actions.axis(MOVE), Vec2::Y);
        actions.press(ARROW_UP);
        assert_eq!(actions.axis(MOVE), Vec2::Y);
        actions.press(KEY_D);
        assert!((actions.axis(MOVE).length() - 1.0).abs() < f32::EPSILON);
        assert!(actions.axis(MOVE).x > 0.0);
    }

    #[test]
    fn unbound_actions_are_never_pressed() {
        let mut actions = Actions::new(Bindings::new());
        actions.press(SPACE);
        assert_eq!(next_tick_sees(&mut actions, JUMP), IDLE);
        assert_eq!(actions.axis(MOVE), Vec2::ZERO);
    }

    #[test]
    fn a_snapshot_holds_every_action_by_name_as_its_phase_sees_it() {
        let mut actions = Actions::new(bindings());
        actions.press(SPACE);
        actions.press(KEY_D);
        actions.begin_phase(Phase::Input);
        let mut snapshot = ActionSnapshot::default();
        actions.snapshot(&mut snapshot);
        let jump = snapshot
            .button(JUMP.name())
            .expect("bound actions are in the snapshot");
        assert_eq!(
            (jump.is_pressed, jump.just_pressed, jump.just_released),
            JUST_PRESSED
        );
        assert!(
            snapshot
                .button(FIRE.name())
                .is_some_and(|fire| !fire.is_pressed)
        );
        assert_eq!(snapshot.axis(MOVE.name()), Some(Vec2::X));
        actions.begin_phase(Phase::Input);
        actions.snapshot(&mut snapshot);
        assert!(
            snapshot
                .button(JUMP.name())
                .is_some_and(|jump| jump.is_pressed && !jump.just_pressed),
            "a snapshot is refilled, not added to"
        );
    }
}
