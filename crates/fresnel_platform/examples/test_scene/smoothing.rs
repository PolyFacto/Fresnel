//! The test scene's anti-aliasing (docs/architecture/rendering.md#anti-aliasing): keys to compare the edge
//! anti-aliasing methods, to drift the camera and to snap it to whole pixels, so that they are judged still and
//! moving.

use std::f32::consts::TAU;

use fresnel_app::FrameTime;
use fresnel_core::info;
use fresnel_core::math::{UVec2, Vec2, Vec3};
use fresnel_ecs::{Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_platform::WindowState;
use fresnel_render::{AntiAliasing, Camera};

/// Radius of the circle the drifting camera's target goes round, in meters.
const DRIFT_RADIUS_M: f32 = 1.0;
/// Seconds the drifting camera takes to go once round its circle: a quarter of a meter per second, a few dozen
/// pixels per second at every resolution, each frame landing between pixels.
const DRIFT_TURN_SECS: f32 = 25.0;

const NEXT_ANTI_ALIASING: ButtonAction = ButtonAction::new("demo.next_anti_aliasing");
const SWITCH_DRIFT: ButtonAction = ButtonAction::new("demo.switch_camera_drift");
const SWITCH_SNAP: ButtonAction = ButtonAction::new("demo.switch_pixel_snap");

/// The camera's drift around where it looked at first, and whether it moves by whole pixels.
pub struct CameraMotion {
    center: Vec3,
    /// Radians round the circle.
    angle: f32,
    is_drifting: bool,
    /// Whether the world moves across the screen by whole pixels only: a still sprite is then drawn the same at
    /// every frame.
    is_pixel_snapped: bool,
}
impl Resource for CameraMotion {}

/// Binds the keys: A for the next edge anti-aliasing, C to drift the camera or stop it, P to snap it to whole
/// pixels or not.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(NEXT_ANTI_ALIASING, ButtonInput::Key(KeyCode::KeyA));
    bindings.bind_button(SWITCH_DRIFT, ButtonInput::Key(KeyCode::KeyC));
    bindings.bind_button(SWITCH_SNAP, ButtonInput::Key(KeyCode::KeyP));
}

/// Sets the default anti-aliasing and a still camera, not snapped, looking at `camera`'s target.
pub fn insert(world: &mut World, camera: &Camera) {
    let anti_aliasing = AntiAliasing::default();
    world.insert_resource(anti_aliasing);
    world.insert_resource(CameraMotion {
        center: camera.target,
        angle: 0.0,
        is_drifting: false,
        is_pixel_snapped: false,
    });
    info!(
        "anti-aliasing: {anti_aliasing}; A for the next edge anti-aliasing, C to drift the camera, P to snap it to \
         whole pixels"
    );
}

/// "on" or "off", as `is_on` says.
fn on_off(is_on: bool) -> &'static str {
    if is_on { "on" } else { "off" }
}

/// Applies the keys pressed since the previous frame (presentation).
pub fn control(
    actions: Res<Actions>,
    mut anti_aliasing: ResMut<AntiAliasing>,
    mut motion: ResMut<CameraMotion>,
) {
    if actions.just_pressed(NEXT_ANTI_ALIASING) {
        *anti_aliasing = match *anti_aliasing {
            AntiAliasing::Off => AntiAliasing::Fxaa,
            AntiAliasing::Fxaa => AntiAliasing::Smaa,
            AntiAliasing::Smaa => AntiAliasing::Coverage,
            AntiAliasing::Coverage => AntiAliasing::Off,
        };
        info!("anti-aliasing: {}", *anti_aliasing);
    }
    if actions.just_pressed(SWITCH_DRIFT) {
        motion.is_drifting = !motion.is_drifting;
        info!("camera drift: {}", on_off(motion.is_drifting));
    }
    if actions.just_pressed(SWITCH_SNAP) {
        motion.is_pixel_snapped = !motion.is_pixel_snapped;
        info!(
            "camera snapped to whole pixels: {}",
            on_off(motion.is_pixel_snapped)
        );
    }
}

/// Moves the camera's target round its circle while it drifts, snapped to whole pixels if asked (presentation).
pub fn move_camera(
    time: Res<FrameTime>,
    window: Res<WindowState>,
    mut motion: ResMut<CameraMotion>,
    mut camera: ResMut<Camera>,
) {
    if motion.is_drifting {
        motion.angle = (motion.angle + TAU * time.frame_secs() / DRIFT_TURN_SECS).rem_euclid(TAU);
    }
    camera.target = motion.center + (Vec2::from_angle(motion.angle) * DRIFT_RADIUS_M).extend(0.0);
    if motion.is_pixel_snapped {
        camera.target = snapped_target(&camera, UVec2::new(window.width(), window.height()));
    }
}

/// The target of `camera`, seen through a viewport of `viewport` pixels, moved across the view so that the
/// world's origin, and with it every point of the world, lands on whole pixels.
fn snapped_target(camera: &Camera, viewport: UVec2) -> Vec3 {
    let view = camera.view(viewport);
    let origin = view.world_to_screen(Vec3::ZERO);
    // Moving the target a fraction of a pixel right moves the world as much left.
    let center = viewport.as_vec2() / 2.0;
    let ray = view.screen_ray(center + (origin - origin.round()));
    let along = (camera.target - ray.origin()).dot(ray.direction());
    ray.point_at(along)
}
