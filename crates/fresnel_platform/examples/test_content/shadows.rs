//! Keys to change what the shadows may cost, as a game's settings menu would (docs/architecture/rendering.md#shadows):
//! H turns them off or on, K goes to the next count of depths read along each way, O to the next count of lights
//! casting shadows at one place, J switches between half the screen's resolution and all of it. Each change makes a
//! custom profile of the `RenderQuality`, and is logged. Shared by the demos lit with shadows.

use fresnel_core::info;
use fresnel_ecs::{Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_render::{MAX_SHADOWED_LIGHTS, RenderQuality, ShadowQuality, ShadowResolution};

/// The steps K goes through.
const STEPS: [u32; 5] = [8, 12, 16, 24, 32];

const SWITCH_SHADOWS: ButtonAction = ButtonAction::new("demo.switch_shadows");
const NEXT_STEPS: ButtonAction = ButtonAction::new("demo.next_shadow_steps");
const NEXT_LIGHTS: ButtonAction = ButtonAction::new("demo.next_shadowed_lights");
const SWITCH_RESOLUTION: ButtonAction = ButtonAction::new("demo.switch_shadow_resolution");

/// The shadows' settings H gives back when it turns them on again.
#[derive(Clone, Copy, Debug, Default)]
pub struct SavedShadows(ShadowQuality);

impl Resource for SavedShadows {}

/// Binds the keys: H, K, O and J, by their place on the keyboard: the same letters on QWERTY and AZERTY keyboards.
pub fn bind(bindings: &mut Bindings) {
    for (action, key) in [
        (SWITCH_SHADOWS, KeyCode::KeyH),
        (NEXT_STEPS, KeyCode::KeyK),
        (NEXT_LIGHTS, KeyCode::KeyO),
        (SWITCH_RESOLUTION, KeyCode::KeyJ),
    ] {
        bindings.bind_button(action, ButtonInput::Key(key));
    }
}

/// Adds what the keys need to `world`, whose `RenderQuality` the game set (the default one if not), and logs the
/// shadows' settings.
pub fn insert(world: &mut World) {
    let quality = world
        .resource::<RenderQuality>()
        .copied()
        .unwrap_or_default();
    world.insert_resource(quality);
    world.insert_resource(SavedShadows(quality.shadows.unwrap_or_default()));
    info!(
        "shadows: {}; H turns them off or on, K for the next steps, O for the next count of lights, J for the other \
         resolution",
        describe(quality.shadows)
    );
}

/// Applies the keys pressed since the previous frame (presentation).
pub fn control(
    actions: Res<Actions>,
    mut quality: ResMut<RenderQuality>,
    mut saved: ResMut<SavedShadows>,
) {
    let before = quality.shadows;
    if actions.just_pressed(SWITCH_SHADOWS) {
        quality.shadows = match quality.shadows {
            Some(shadows) => {
                saved.0 = shadows;
                None
            }
            None => Some(saved.0),
        };
    }
    if let Some(shadows) = &mut quality.shadows {
        if actions.just_pressed(NEXT_STEPS) {
            shadows.steps = next(&STEPS, shadows.steps);
        }
        if actions.just_pressed(NEXT_LIGHTS) {
            shadows.max_lights = shadows.max_lights % MAX_SHADOWED_LIGHTS + 1;
        }
        if actions.just_pressed(SWITCH_RESOLUTION) {
            shadows.resolution = match shadows.resolution {
                ShadowResolution::Half => ShadowResolution::Full,
                ShadowResolution::Full => ShadowResolution::Half,
            };
        }
    }
    if quality.shadows != before {
        info!("shadows: {}", describe(quality.shadows));
    }
}

/// The value after `current` in `values`, the first after the last (or when `current` is not among them).
fn next<T: Copy + PartialEq>(values: &[T], current: T) -> T {
    let index = values.iter().position(|value| *value == current);
    values[index.map_or(0, |index| (index + 1) % values.len())]
}

/// How `shadows` show in the log.
pub fn describe(shadows: Option<ShadowQuality>) -> String {
    shadows.map_or_else(|| "off".to_owned(), |shadows| shadows.to_string())
}
