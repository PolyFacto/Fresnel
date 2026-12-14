//! PROTOTYPE (issue #192): the keys and options trying the screen-space reflections. R the mode, H half resolution,
//! F the floor's roughness, V the floor as metal, N the steps, Y the history's share.

use fresnel_core::info;
use fresnel_ecs::{Res, ResMut};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_render::{ReflectionMode, Reflections};

const NEXT_MODE: ButtonAction = ButtonAction::new("demo.reflection_mode");
const SWITCH_HALF: ButtonAction = ButtonAction::new("demo.reflection_half");
const NEXT_FLOOR: ButtonAction = ButtonAction::new("demo.reflection_floor");
const SWITCH_ALONE: ButtonAction = ButtonAction::new("demo.reflection_alone");
const NEXT_STEPS: ButtonAction = ButtonAction::new("demo.reflection_steps");
const NEXT_SHARE: ButtonAction = ButtonAction::new("demo.reflection_share");
const SWITCH_ENVIRONMENT: ButtonAction = ButtonAction::new("demo.reflection_environment");

const FLOORS: [Option<f32>; 5] = [None, Some(0.05), Some(0.15), Some(0.3), Some(0.45)];
const STEPS: [u32; 4] = [16, 32, 64, 128];
const SHARES: [f32; 3] = [1.0, 0.2, 0.1];

pub fn bind(bindings: &mut Bindings) {
    for (action, key) in [
        (NEXT_MODE, KeyCode::KeyR),
        (SWITCH_HALF, KeyCode::KeyH),
        (NEXT_FLOOR, KeyCode::KeyF),
        (SWITCH_ALONE, KeyCode::KeyV),
        (NEXT_STEPS, KeyCode::KeyN),
        (NEXT_SHARE, KeyCode::KeyY),
        (SWITCH_ENVIRONMENT, KeyCode::KeyE),
    ] {
        bindings.bind_button(action, ButtonInput::Key(key));
    }
}

/// The settings the command line asks for.
pub fn from_options(option: impl Fn(&str) -> Option<String>) -> Reflections {
    let mut reflections = Reflections::default();
    match option("--reflections").as_deref() {
        Some("mirror") => reflections.mode = ReflectionMode::MirrorBlur,
        Some("stochastic") => reflections.mode = ReflectionMode::Stochastic,
        _ => {}
    }
    if let Some(value) = option("--floor-roughness").and_then(|value| value.parse().ok()) {
        reflections.floor_roughness = Some(value);
    }
    if let Some(value) = option("--reflection-steps").and_then(|value| value.parse().ok()) {
        reflections.steps = value;
    }
    if let Some(value) = option("--reflection-share").and_then(|value| value.parse().ok()) {
        reflections.current_share = value;
    }
    if let Some(value) = option("--reflection-scale") {
        reflections.is_half_resolution = value == "2";
    }
    if let Some(value) = option("--floor-metallic").and_then(|value| value.parse().ok()) {
        reflections.floor_metallic = value;
    }
    if let Some(value) = option("--environment") {
        reflections.uses_environment = value == "1";
    }
    reflections
}

fn next<T: Copy + PartialEq>(values: &[T], current: T) -> T {
    let index = values
        .iter()
        .position(|&value| value == current)
        .unwrap_or(0);
    values[(index + 1) % values.len()]
}

pub fn control(actions: Res<Actions>, mut reflections: ResMut<Reflections>) {
    let before = *reflections;
    if actions.just_pressed(NEXT_MODE) {
        reflections.mode = reflections.mode.next();
    }
    reflections.is_half_resolution ^= actions.just_pressed(SWITCH_HALF);
    if actions.just_pressed(SWITCH_ALONE) {
        reflections.floor_metallic = 1.0 - reflections.floor_metallic;
    }
    if actions.just_pressed(NEXT_FLOOR) {
        reflections.floor_roughness = next(&FLOORS, reflections.floor_roughness);
    }
    if actions.just_pressed(NEXT_STEPS) {
        reflections.steps = next(&STEPS, reflections.steps);
    }
    if actions.just_pressed(NEXT_SHARE) {
        reflections.current_share = next(&SHARES, reflections.current_share);
    }
    reflections.uses_environment ^= actions.just_pressed(SWITCH_ENVIRONMENT);
    if *reflections != before {
        info!("reflections: {:?}", *reflections);
    }
}
