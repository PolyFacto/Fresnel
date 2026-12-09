//! The test scene's anti-aliasing (docs/architecture/rendering.md#anti-aliasing): keys to compare the edge
//! anti-aliasing methods and specular anti-aliasing, and to drift the camera, so that they are judged still and
//! moving.

use std::f32::consts::TAU;

use fresnel_app::FrameTime;
use fresnel_core::info;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_render::{AntiAliasing, Camera, EdgeAntiAliasing};

/// Radius of the circle the drifting camera's target goes round, in meters.
const DRIFT_RADIUS_M: f32 = 1.0;
/// Seconds the drifting camera takes to go once round its circle: a quarter of a meter per second, a few dozen
/// pixels per second at every resolution, each frame landing between pixels.
const DRIFT_TURN_SECS: f32 = 25.0;

const NEXT_EDGES: ButtonAction = ButtonAction::new("demo.next_edge_anti_aliasing");
const SWITCH_SPECULAR: ButtonAction = ButtonAction::new("demo.switch_specular_anti_aliasing");
const SWITCH_DRIFT: ButtonAction = ButtonAction::new("demo.switch_camera_drift");

/// The camera's drift around where it looked at first.
pub struct CameraDrift {
    center: Vec3,
    /// Radians round the circle.
    angle: f32,
    is_drifting: bool,
}
impl Resource for CameraDrift {}

/// Binds the keys: A for the next edge anti-aliasing, S to switch specular anti-aliasing, C to drift the camera or
/// stop it.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(NEXT_EDGES, ButtonInput::Key(KeyCode::KeyA));
    bindings.bind_button(SWITCH_SPECULAR, ButtonInput::Key(KeyCode::KeyS));
    bindings.bind_button(SWITCH_DRIFT, ButtonInput::Key(KeyCode::KeyC));
}

/// Sets the default anti-aliasing and a still camera looking at `camera`'s target.
pub fn insert(world: &mut World, camera: &Camera) {
    let anti_aliasing = AntiAliasing::default();
    world.insert_resource(anti_aliasing);
    world.insert_resource(CameraDrift {
        center: camera.target,
        angle: 0.0,
        is_drifting: false,
    });
    info!(
        "anti-aliasing: {}; A for the next edge anti-aliasing, S to switch specular anti-aliasing, C to drift the \
         camera",
        describe(&anti_aliasing)
    );
}

/// Applies the keys pressed since the previous frame (presentation).
pub fn control(
    actions: Res<Actions>,
    mut anti_aliasing: ResMut<AntiAliasing>,
    mut drift: ResMut<CameraDrift>,
) {
    if actions.just_pressed(NEXT_EDGES) {
        anti_aliasing.edges = match anti_aliasing.edges {
            EdgeAntiAliasing::Off => EdgeAntiAliasing::Fxaa,
            EdgeAntiAliasing::Fxaa => EdgeAntiAliasing::Smaa,
            EdgeAntiAliasing::Smaa => EdgeAntiAliasing::Coverage,
            EdgeAntiAliasing::Coverage => EdgeAntiAliasing::Off,
        };
        info!("anti-aliasing: {}", describe(&anti_aliasing));
    }
    if actions.just_pressed(SWITCH_SPECULAR) {
        anti_aliasing.is_specular_enabled = !anti_aliasing.is_specular_enabled;
        info!("anti-aliasing: {}", describe(&anti_aliasing));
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

/// How `anti_aliasing` shows in the log.
fn describe(anti_aliasing: &AntiAliasing) -> String {
    format!(
        "edges {:?}, specular {}",
        anti_aliasing.edges,
        if anti_aliasing.is_specular_enabled {
            "on"
        } else {
            "off"
        }
    )
}
