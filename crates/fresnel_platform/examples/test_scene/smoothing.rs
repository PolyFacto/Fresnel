//! The test scene's smoothing (docs/architecture/rendering.md#anti-aliasing): keys to compare the anti-aliasing
//! methods and the mipmap biases of packed sprites, and to drift the camera, so that they are judged
//! still and moving.

use std::f32::consts::TAU;

use fresnel_app::FrameTime;
use fresnel_core::info;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_render::{AntiAliasing, Camera, MipmapBias, RenderQuality};

/// Radius of the circle the drifting camera's target goes round, in meters.
const DRIFT_RADIUS_M: f32 = 1.0;
/// Seconds the drifting camera takes to go once round its circle: a quarter of a meter per second, a few dozen
/// pixels per second at every resolution, each frame landing between pixels.
const DRIFT_TURN_SECS: f32 = 25.0;

/// The mipmap biases M goes through, from the default: steadier, then sharper, then the full size alone, as
/// sprites were drawn without mipmaps (the lowest bias the GPU takes).
const MIPMAP_BIASES: [MipmapBias; 6] = [
    MipmapBias::DEFAULT,
    MipmapBias(0.25),
    MipmapBias(0.5),
    MipmapBias(-0.5),
    MipmapBias(-0.25),
    MipmapBias(-16.0),
];

const NEXT_ANTI_ALIASING: ButtonAction = ButtonAction::new("demo.next_anti_aliasing");
const NEXT_MIPMAP_BIAS: ButtonAction = ButtonAction::new("demo.next_mipmap_bias");
const SWITCH_DRIFT: ButtonAction = ButtonAction::new("demo.switch_camera_drift");

/// The camera's drift around where it looked at first.
pub struct CameraDrift {
    center: Vec3,
    /// Radians round the circle.
    angle: f32,
    is_drifting: bool,
}
impl Resource for CameraDrift {}

/// Binds the keys: A for the next anti-aliasing, M for the next mipmap bias, C to drift the camera or stop it.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(NEXT_ANTI_ALIASING, ButtonInput::Key(KeyCode::KeyA));
    bindings.bind_button(NEXT_MIPMAP_BIAS, ButtonInput::Key(KeyCode::KeyM));
    bindings.bind_button(SWITCH_DRIFT, ButtonInput::Key(KeyCode::KeyC));
}

/// Sets the default quality and mipmap bias, and a still camera looking at `camera`'s target.
pub fn insert(world: &mut World, camera: &Camera) {
    let quality = RenderQuality::default();
    let anti_aliasing = quality.anti_aliasing;
    world.insert_resource(quality);
    world.insert_resource(MipmapBias::default());
    world.insert_resource(CameraDrift {
        center: camera.target,
        angle: 0.0,
        is_drifting: false,
    });
    info!(
        "anti-aliasing: {anti_aliasing}; A for the next anti-aliasing, M for the next mipmap bias, C to drift the \
         camera"
    );
}

/// Applies the keys pressed since the previous frame (presentation).
pub fn control(
    actions: Res<Actions>,
    mut quality: ResMut<RenderQuality>,
    mut mipmap_bias: ResMut<MipmapBias>,
    mut drift: ResMut<CameraDrift>,
) {
    if actions.just_pressed(NEXT_ANTI_ALIASING) {
        quality.anti_aliasing = match quality.anti_aliasing {
            AntiAliasing::Off => AntiAliasing::Fxaa,
            AntiAliasing::Fxaa => AntiAliasing::Smaa,
            AntiAliasing::Smaa => AntiAliasing::Taa,
            AntiAliasing::Taa => AntiAliasing::Off,
        };
        info!("anti-aliasing: {}", quality.anti_aliasing);
    }
    if actions.just_pressed(NEXT_MIPMAP_BIAS) {
        let index = MIPMAP_BIASES
            .iter()
            .position(|&bias| bias == *mipmap_bias)
            .map_or(0, |index| (index + 1) % MIPMAP_BIASES.len());
        *mipmap_bias = MIPMAP_BIASES[index];
        if *mipmap_bias == MIPMAP_BIASES[MIPMAP_BIASES.len() - 1] {
            info!("mipmap bias: full size only, as without mipmaps");
        } else {
            info!("mipmap bias: {}", mipmap_bias.0);
        }
    }
    if actions.just_pressed(SWITCH_DRIFT) {
        drift.is_drifting = !drift.is_drifting;
        info!(
            "camera: {}",
            if drift.is_drifting {
                "drifting"
            } else {
                "still"
            }
        );
    }
}

/// Moves the camera's target round its circle while it drifts (presentation).
pub fn drift_camera(
    time: Res<FrameTime>,
    mut drift: ResMut<CameraDrift>,
    mut camera: ResMut<Camera>,
) {
    if !drift.is_drifting {
        return;
    }
    drift.angle = (drift.angle + TAU * time.frame_secs() / DRIFT_TURN_SECS).rem_euclid(TAU);
    let offset = Vec2::from_angle(drift.angle) * DRIFT_RADIUS_M;
    camera.target = drift.center + offset.extend(0.0);
}
