//! The showcase's settings keys, as a game's settings menu would set them: 1 to 4 choose a quality preset, X, B and
//! L then change one effect each (the anti-aliasing, the bloom, the lights' limits), which makes a custom profile;
//! T switches the tonemapper, V VSync. Each change is logged, and F3's overlay shows the quality in use.

use fresnel_core::info;
use fresnel_ecs::{Res, ResMut};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_platform::FramePacing;
use fresnel_render::{
    AntiAliasing, BloomResolution, LightCulling, QualityPreset, RenderQuality, Tonemapping,
};

/// The keys choosing each preset, with their actions.
const PRESETS: [(KeyCode, ButtonAction, QualityPreset); 4] = [
    (
        KeyCode::Digit1,
        ButtonAction::new("demo.preset_low"),
        QualityPreset::Low,
    ),
    (
        KeyCode::Digit2,
        ButtonAction::new("demo.preset_medium"),
        QualityPreset::Medium,
    ),
    (
        KeyCode::Digit3,
        ButtonAction::new("demo.preset_high"),
        QualityPreset::High,
    ),
    (
        KeyCode::Digit4,
        ButtonAction::new("demo.preset_ultra"),
        QualityPreset::Ultra,
    ),
];
const NEXT_ANTI_ALIASING: ButtonAction = ButtonAction::new("demo.next_anti_aliasing");
const NEXT_BLOOM: ButtonAction = ButtonAction::new("demo.next_bloom");
const NEXT_LIGHT_LIMITS: ButtonAction = ButtonAction::new("demo.next_light_limits");
const NEXT_TONEMAPPING: ButtonAction = ButtonAction::new("demo.next_tonemapping");
const SWITCH_VSYNC: ButtonAction = ButtonAction::new("demo.switch_vsync");

/// Binds the keys: 1 to 4, X, B, L, T and V, by their place on the keyboard: the same letters on QWERTY and
/// AZERTY keyboards, away from the movement's.
pub fn bind(bindings: &mut Bindings) {
    for (key, action, _) in PRESETS {
        bindings.bind_button(action, ButtonInput::Key(key));
    }
    for (action, key) in [
        (NEXT_ANTI_ALIASING, KeyCode::KeyX),
        (NEXT_BLOOM, KeyCode::KeyB),
        (NEXT_LIGHT_LIMITS, KeyCode::KeyL),
        (NEXT_TONEMAPPING, KeyCode::KeyT),
        (SWITCH_VSYNC, KeyCode::KeyV),
    ] {
        bindings.bind_button(action, ButtonInput::Key(key));
    }
}

/// The anti-aliasing after `anti_aliasing`: from the cheapest to the finest, then none.
fn next_anti_aliasing(anti_aliasing: AntiAliasing) -> AntiAliasing {
    match anti_aliasing {
        AntiAliasing::Off => AntiAliasing::Fxaa,
        AntiAliasing::Fxaa => AntiAliasing::Smaa,
        AntiAliasing::Smaa => AntiAliasing::Taa,
        AntiAliasing::Taa => AntiAliasing::Off,
    }
}

/// The bloom after `bloom`: half the screen's resolution, a quarter, then none.
fn next_bloom(bloom: Option<BloomResolution>) -> Option<BloomResolution> {
    match bloom {
        Some(BloomResolution::Half) => Some(BloomResolution::Quarter),
        Some(BloomResolution::Quarter) => None,
        None => Some(BloomResolution::Half),
    }
}

/// The lights' limits after `culling`: each preset's in turn, from the cheapest.
fn next_light_limits(culling: LightCulling) -> LightCulling {
    let limits = QualityPreset::ALL.map(|preset| preset.quality().light_culling);
    let next = limits
        .iter()
        .position(|limit| limit.max_point_lights > culling.max_point_lights)
        .unwrap_or(0);
    limits[next]
}

/// Applies the keys pressed since the previous frame (presentation).
pub fn control(
    actions: Res<Actions>,
    mut quality: ResMut<RenderQuality>,
    mut tonemapping: ResMut<Tonemapping>,
    mut pacing: ResMut<FramePacing>,
) {
    let before = *quality;
    for (_, action, preset) in PRESETS {
        if actions.just_pressed(action) {
            *quality = preset.quality();
        }
    }
    if actions.just_pressed(NEXT_ANTI_ALIASING) {
        quality.anti_aliasing = next_anti_aliasing(quality.anti_aliasing);
    }
    if actions.just_pressed(NEXT_BLOOM) {
        quality.bloom = next_bloom(quality.bloom);
    }
    if actions.just_pressed(NEXT_LIGHT_LIMITS) {
        quality.light_culling = next_light_limits(quality.light_culling);
    }
    if *quality != before {
        info!("quality: {}", *quality);
    }
    if actions.just_pressed(NEXT_TONEMAPPING) {
        *tonemapping = match *tonemapping {
            Tonemapping::AgX => Tonemapping::AcesFilmic,
            Tonemapping::AcesFilmic => Tonemapping::AgX,
        };
        info!("tonemapping: {:?}", *tonemapping);
    }
    if actions.just_pressed(SWITCH_VSYNC) {
        pacing.is_vsync_enabled = !pacing.is_vsync_enabled;
    }
}
