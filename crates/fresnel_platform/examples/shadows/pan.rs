//! The shadows demo's camera: W A S D (Z Q S D) pan it over the ground, to take casters out of the view while
//! their shadows stay in.

use fresnel_app::FrameTime;
use fresnel_core::math::Vec2;
use fresnel_ecs::{Res, ResMut};
use fresnel_input::{Actions, AxisAction, Bindings, ButtonAxis, ButtonInput, KeyCode};
use fresnel_render::Camera;

/// Meters per second the camera pans at.
const PAN_SPEED_M_PER_S: f32 = 3.0;

const PAN: AxisAction = AxisAction::new("demo.pan");

/// Binds W A S D (Z Q S D on AZERTY keyboards, the same keys) to pan the camera.
pub fn bind(bindings: &mut Bindings) {
    let key = ButtonInput::Key;
    bindings.bind_axis(
        PAN,
        ButtonAxis {
            up: key(KeyCode::KeyW),
            down: key(KeyCode::KeyS),
            left: key(KeyCode::KeyA),
            right: key(KeyCode::KeyD),
        },
    );
}

/// Pans the camera over the ground, up the screen and to its right, while the keys are held (presentation).
pub fn pan(actions: Res<Actions>, time: Res<FrameTime>, mut camera: ResMut<Camera>) {
    let pan = actions.axis(PAN);
    if pan == Vec2::ZERO {
        return;
    }
    let (yaw_sin, yaw_cos) = camera.angle.yaw.sin_cos();
    let ahead = Vec2::new(yaw_sin, yaw_cos);
    let right = Vec2::new(yaw_cos, -yaw_sin);
    let step = (right * pan.x + ahead * pan.y) * PAN_SPEED_M_PER_S * time.frame_secs();
    camera.target += step.extend(0.0);
}
