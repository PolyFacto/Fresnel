//! Tests of the mapping from the events of the devices to the actions, without a device: the
//! events are built by hand, as the platform would send them.

use fresnel_input::{
    Axis2dAction, Axis2dBinding, AxisAction, AxisBinding, AxisDirection, ButtonAction,
    ButtonBinding, Input, Stick,
};
use fresnel_math::Vec2;
use fresnel_platform::{
    Event, GamepadAxis, GamepadButton, GamepadId, GamepadKind, Key, MouseButton,
};

const EPSILON: f32 = 1e-6;
const PAD: GamepadId = GamepadId::from_raw(1);
const OTHER_PAD: GamepadId = GamepadId::from_raw(2);

fn press(key: Key) -> Event {
    Event::KeyPressed { key, repeat: false }
}

fn release(key: Key) -> Event {
    Event::KeyReleased { key }
}

fn pad_axis(gamepad: GamepadId, axis: GamepadAxis, value: f32) -> Event {
    Event::GamepadAxisMoved {
        gamepad,
        axis,
        value,
    }
}

fn input_with_jump() -> (Input, ButtonAction) {
    let mut input = Input::new();
    let jump = input.add_button("jump");
    input.bind(jump, Key::Space);
    input.bind(jump, GamepadButton::South);
    (input, jump)
}

fn input_with_move() -> (Input, Axis2dAction) {
    let mut input = Input::new();
    let movement = input.add_axis_2d("move");
    input.bind(movement, Axis2dBinding::WASD);
    input.bind(movement, Stick::Left);
    (input, movement)
}

fn assert_vec(actual: Vec2, expected: Vec2) {
    assert!(
        (actual - expected).length() < EPSILON,
        "{actual} is not {expected}"
    );
}

#[test]
fn a_button_is_just_pressed_then_held_then_just_released() {
    let (mut input, jump) = input_with_jump();

    input.update(&[press(Key::Space)]);
    let frame = input.frame();
    assert!(frame.pressed(jump) && frame.just_pressed(jump) && !frame.just_released(jump));

    input.update(&[]);
    let frame = input.frame();
    assert!(frame.pressed(jump) && !frame.just_pressed(jump));

    input.update(&[release(Key::Space)]);
    let frame = input.frame();
    assert!(!frame.pressed(jump) && frame.just_released(jump));
}

#[test]
fn a_press_and_a_release_in_one_frame_are_both_seen() {
    let (mut input, jump) = input_with_jump();
    input.update(&[press(Key::Space), release(Key::Space)]);
    let frame = input.frame();
    assert!(!frame.pressed(jump));
    assert!(frame.just_pressed(jump));
    assert!(frame.just_released(jump));
}

#[test]
fn repeats_of_the_system_are_not_presses() {
    let (mut input, jump) = input_with_jump();
    input.update(&[press(Key::Space)]);
    input.update(&[Event::KeyPressed {
        key: Key::Space,
        repeat: true,
    }]);
    assert!(input.frame().pressed(jump));
    assert!(!input.frame().just_pressed(jump));
}

#[test]
fn an_action_stays_held_while_any_of_its_bindings_is() {
    let (mut input, jump) = input_with_jump();
    input.update(&[
        press(Key::Space),
        Event::GamepadButtonPressed {
            gamepad: PAD,
            button: GamepadButton::South,
        },
    ]);
    input.update(&[release(Key::Space)]);
    assert!(input.frame().pressed(jump));
    assert!(!input.frame().just_released(jump));
}

#[test]
fn unbound_inputs_do_nothing() {
    let (mut input, jump) = input_with_jump();
    input.update(&[press(Key::Enter)]);
    assert!(!input.frame().pressed(jump));
}

#[test]
fn mouse_buttons_and_gamepad_axes_press_buttons() {
    let mut input = Input::new();
    let attack = input.add_button("attack");
    input.bind(attack, MouseButton::Left);
    let aim = input.add_button("aim");
    input.bind(
        aim,
        ButtonBinding::GamepadAxis(GamepadAxis::LeftTrigger, AxisDirection::Positive),
    );

    input.update(&[
        Event::MouseButtonPressed {
            button: MouseButton::Left,
            x: 0.0,
            y: 0.0,
        },
        pad_axis(PAD, GamepadAxis::LeftTrigger, 0.4),
    ]);
    assert!(input.frame().pressed(attack));
    assert!(!input.frame().pressed(aim));

    input.update(&[pad_axis(PAD, GamepadAxis::LeftTrigger, 0.6)]);
    assert!(input.frame().just_pressed(aim));
}

#[test]
fn an_axis_near_the_threshold_does_not_flicker() {
    let mut input = Input::new();
    let aim = input.add_button("aim");
    input.bind(
        aim,
        ButtonBinding::GamepadAxis(GamepadAxis::LeftTrigger, AxisDirection::Positive),
    );

    input.update(&[pad_axis(PAD, GamepadAxis::LeftTrigger, 0.51)]);
    assert!(input.frame().just_pressed(aim));
    input.update(&[
        pad_axis(PAD, GamepadAxis::LeftTrigger, 0.49),
        pad_axis(PAD, GamepadAxis::LeftTrigger, 0.51),
        pad_axis(PAD, GamepadAxis::LeftTrigger, 0.45),
    ]);
    let frame = input.frame();
    assert!(frame.pressed(aim) && !frame.just_pressed(aim) && !frame.just_released(aim));

    input.update(&[pad_axis(PAD, GamepadAxis::LeftTrigger, 0.3)]);
    assert!(input.frame().just_released(aim));
}

#[test]
fn a_press_between_two_ticks_is_never_lost() {
    let (mut input, jump) = input_with_jump();
    input.sample_tick();

    // A tap shorter than a tick, over frames that run no tick.
    input.update(&[press(Key::Space)]);
    input.update(&[release(Key::Space)]);
    input.update(&[]);

    let tick = input.sample_tick();
    assert!(!tick.pressed(jump));
    assert!(tick.just_pressed(jump));
    assert!(tick.just_released(jump));

    let tick = input.sample_tick();
    assert!(!tick.just_pressed(jump) && !tick.just_released(jump));
}

#[test]
fn tick_reads_the_last_sample_again() {
    let (mut input, jump) = input_with_jump();
    input.update(&[press(Key::Space)]);
    let sample = input.sample_tick().clone();

    // The frame moves on, but no tick is sampled: the last sample stays as it was.
    input.update(&[release(Key::Space)]);
    assert_eq!(input.tick(), &sample);
    assert!(input.tick().just_pressed(jump));
}

#[test]
fn only_the_first_tick_of_a_frame_sees_a_press() {
    let (mut input, jump) = input_with_jump();
    input.update(&[press(Key::Space)]);

    let first = input.sample_tick();
    assert!(first.pressed(jump) && first.just_pressed(jump));
    let second = input.sample_tick();
    assert!(second.pressed(jump) && !second.just_pressed(jump));
}

#[test]
fn ticks_and_frames_keep_their_own_edges() {
    let (mut input, jump) = input_with_jump();
    input.update(&[press(Key::Space)]);
    input.update(&[]);
    assert!(!input.frame().just_pressed(jump));
    assert!(input.sample_tick().just_pressed(jump));
}

#[test]
fn keys_give_a_2d_axis_with_diagonals_of_length_one() {
    let (mut input, movement) = input_with_move();

    input.update(&[press(Key::D)]);
    assert_vec(input.frame().axis_2d(movement), Vec2::X);

    input.update(&[press(Key::W)]);
    let diagonal = input.frame().axis_2d(movement);
    assert!((diagonal.length() - 1.0).abs() < EPSILON);
    assert!(diagonal.x > 0.0 && diagonal.y < 0.0);

    input.update(&[press(Key::A)]);
    assert_vec(input.frame().axis_2d(movement), Vec2::NEG_Y);
}

#[test]
fn a_stick_gives_a_2d_axis_past_its_dead_zone() {
    let (mut input, movement) = input_with_move();

    input.update(&[pad_axis(PAD, GamepadAxis::LeftX, 0.05)]);
    assert_vec(input.frame().axis_2d(movement), Vec2::ZERO);

    input.update(&[pad_axis(PAD, GamepadAxis::LeftX, 1.0)]);
    assert_vec(input.frame().axis_2d(movement), Vec2::X);
}

#[test]
fn the_binding_pushed_furthest_wins() {
    let (mut input, movement) = input_with_move();
    input.update(&[pad_axis(PAD, GamepadAxis::LeftY, 0.5), press(Key::A)]);
    assert_vec(input.frame().axis_2d(movement), Vec2::NEG_X);
}

#[test]
fn a_1d_axis_reads_buttons_and_gamepad_axes() {
    let mut input = Input::new();
    let zoom: AxisAction = input.add_axis("zoom");
    input.bind(
        zoom,
        AxisBinding::Buttons {
            negative: Key::Minus.into(),
            positive: Key::Equals.into(),
        },
    );
    input.bind(zoom, GamepadAxis::RightY);

    input.update(&[press(Key::Minus)]);
    assert!((input.frame().axis(zoom) + 1.0).abs() < EPSILON);

    input.update(&[press(Key::Equals)]);
    assert!(input.frame().axis(zoom).abs() < EPSILON);

    input.update(&[release(Key::Minus), release(Key::Equals)]);
    input.update(&[pad_axis(PAD, GamepadAxis::RightY, 1.0)]);
    assert!((input.frame().axis(zoom) - 1.0).abs() < EPSILON);
    assert!((input.sample_tick().axis(zoom) - 1.0).abs() < EPSILON);
}

#[test]
fn every_gamepad_drives_the_actions() {
    let (mut input, jump) = input_with_jump();
    input.update(&[
        Event::GamepadAdded {
            gamepad: PAD,
            kind: GamepadKind::Xbox,
        },
        Event::GamepadAdded {
            gamepad: OTHER_PAD,
            kind: GamepadKind::PlayStation,
        },
        Event::GamepadButtonPressed {
            gamepad: OTHER_PAD,
            button: GamepadButton::South,
        },
    ]);
    assert!(input.frame().just_pressed(jump));
}

#[test]
fn unplugging_a_gamepad_releases_its_inputs() {
    let (mut input, jump) = input_with_jump();
    let movement = input.add_axis_2d("move");
    input.bind(movement, Stick::Left);
    input.update(&[
        Event::GamepadButtonPressed {
            gamepad: PAD,
            button: GamepadButton::South,
        },
        pad_axis(PAD, GamepadAxis::LeftX, 1.0),
    ]);
    input.update(&[Event::GamepadRemoved { gamepad: PAD }]);
    assert!(input.frame().just_released(jump));
    assert_vec(input.frame().axis_2d(movement), Vec2::ZERO);
}

#[test]
fn rebinding_while_held_presses_and_releases_the_action() {
    let (mut input, jump) = input_with_jump();
    input.update(&[press(Key::Enter)]);
    assert!(!input.frame().pressed(jump));

    input.bind(jump, Key::Enter);
    assert!(input.frame().pressed(jump));
    input.update(&[]);
    assert!(input.frame().just_pressed(jump));

    assert!(input.unbind(jump, Key::Enter));
    assert!(!input.frame().pressed(jump));
    assert!(input.sample_tick().just_released(jump));
    assert!(!input.unbind(jump, Key::Enter));
}

#[test]
fn a_rebind_after_the_frame_was_read_shows_in_the_next_frame() {
    let (mut input, jump) = input_with_jump();
    input.update(&[press(Key::Space)]);
    input.update(&[]);
    assert!(!input.frame().just_released(jump));

    input.unbind(jump, Key::Space);
    input.update(&[]);
    assert!(!input.frame().pressed(jump));
    assert!(input.frame().just_released(jump));
}

#[test]
fn bindings_can_be_listed_replaced_and_cleared() {
    let (mut input, jump) = input_with_jump();
    input.bind(jump, Key::Space);
    assert_eq!(
        input.bindings(jump),
        [
            ButtonBinding::Key(Key::Space),
            ButtonBinding::Gamepad(GamepadButton::South)
        ]
    );

    input.clear_bindings(jump);
    assert_eq!(input.bindings(jump), []);
    input.bind(jump, Key::J);
    input.update(&[press(Key::Space), press(Key::J)]);
    assert_eq!(input.bindings(jump), [ButtonBinding::Key(Key::J)]);
    assert!(input.frame().pressed(jump));
}

#[test]
fn actions_are_found_by_name() {
    let (mut input, jump) = input_with_jump();
    let zoom = input.add_axis("zoom");
    assert_eq!(input.find::<ButtonAction>("jump"), Some(jump));
    assert_eq!(input.find::<AxisAction>("zoom"), Some(zoom));
    assert_eq!(input.find::<AxisAction>("jump"), None);
    assert_eq!(input.name(zoom), "zoom");
}

#[test]
#[should_panic(expected = "an action is already named \"jump\"")]
fn two_actions_cannot_share_a_name() {
    let (mut input, _) = input_with_jump();
    input.add_axis("jump");
}
