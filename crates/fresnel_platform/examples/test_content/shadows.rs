//! Keys to turn the shadows off and on and to compare the depths read along each way
//! (docs/architecture/rendering.md#shadows). Shared by the demos lit with shadows.

use fresnel_core::info;
use fresnel_ecs::{Res, ResMut, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_render::Shadows;

/// The steps K goes through, from the default.
const STEPS: [u32; 5] = [Shadows::DEFAULT_STEPS, 32, 64, 8, 16];

const SWITCH_SHADOWS: ButtonAction = ButtonAction::new("demo.switch_shadows");
const NEXT_STEPS: ButtonAction = ButtonAction::new("demo.next_shadow_steps");

/// Binds the keys: H turns the shadows off or on, K goes to the next steps.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(SWITCH_SHADOWS, ButtonInput::Key(KeyCode::KeyH));
    bindings.bind_button(NEXT_STEPS, ButtonInput::Key(KeyCode::KeyK));
}

/// Sets the shadows to `shadows`.
pub fn insert(world: &mut World, shadows: Shadows) {
    world.insert_resource(shadows);
    info!(
        "shadows: {}; H turns them off or on, K for the next steps",
        describe(&shadows)
    );
}

/// Applies the keys pressed since the previous frame (presentation).
pub fn control(actions: Res<Actions>, mut shadows: ResMut<Shadows>) {
    if actions.just_pressed(SWITCH_SHADOWS) {
        shadows.is_enabled = !shadows.is_enabled;
    } else if actions.just_pressed(NEXT_STEPS) {
        shadows.steps = next(&STEPS, shadows.steps);
    } else {
        return;
    }
    info!("shadows: {}", describe(&shadows));
}

/// The value after `current` in `values`, the first after the last (or when `current` is not among them).
fn next<T: Copy + PartialEq>(values: &[T], current: T) -> T {
    let index = values.iter().position(|value| *value == current);
    values[index.map_or(0, |index| (index + 1) % values.len())]
}

/// How `shadows` show in the log.
fn describe(shadows: &Shadows) -> String {
    if shadows.is_enabled {
        format!(
            "{} steps, {} m towards the sun",
            shadows.steps, shadows.sun_reach_m
        )
    } else {
        "off".to_owned()
    }
}
