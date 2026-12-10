//! Keys to turn the shadows off and on and to compare their settings (docs/architecture/rendering.md#shadows): the
//! assumed thickness of what casts them and the depths read along each way. Shared by the demos lit with shadows.

use fresnel_core::info;
use fresnel_ecs::{Res, ResMut, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_render::Shadows;

/// The thicknesses J goes through, in meters, from the default.
const THICKNESSES_M: [f32; 4] = [Shadows::DEFAULT_THICKNESS_M, 1.0, 2.0, 0.25];
/// The steps K goes through, from the default.
const STEPS: [u32; 5] = [Shadows::DEFAULT_STEPS, 32, 64, 8, 16];

const SWITCH_SHADOWS: ButtonAction = ButtonAction::new("demo.switch_shadows");
const NEXT_THICKNESS: ButtonAction = ButtonAction::new("demo.next_shadow_thickness");
const NEXT_STEPS: ButtonAction = ButtonAction::new("demo.next_shadow_steps");

/// Binds the keys: H turns the shadows off or on, J goes to the next thickness, K to the next steps.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(SWITCH_SHADOWS, ButtonInput::Key(KeyCode::KeyH));
    bindings.bind_button(NEXT_THICKNESS, ButtonInput::Key(KeyCode::KeyJ));
    bindings.bind_button(NEXT_STEPS, ButtonInput::Key(KeyCode::KeyK));
}

/// Sets the shadows to `shadows`.
pub fn insert(world: &mut World, shadows: Shadows) {
    world.insert_resource(shadows);
    info!(
        "shadows: {}; H turns them off or on, J for the next thickness, K for the next steps",
        describe(&shadows)
    );
}

/// Applies the keys pressed since the previous frame (presentation).
pub fn control(actions: Res<Actions>, mut shadows: ResMut<Shadows>) {
    if actions.just_pressed(SWITCH_SHADOWS) {
        shadows.is_enabled = !shadows.is_enabled;
    } else if actions.just_pressed(NEXT_THICKNESS) {
        shadows.thickness_m = next(&THICKNESSES_M, shadows.thickness_m);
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
            "{} m thick, {} steps, {} m towards the sun",
            shadows.thickness_m, shadows.steps, shadows.sun_reach_m
        )
    } else {
        "off".to_owned()
    }
}
