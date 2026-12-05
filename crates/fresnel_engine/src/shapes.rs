//! The debug drawing of the shapes of the physics, once per frame, in the development builds.

use fresnel_debug::DebugDraw;
use fresnel_ecs::{Query, Res, ResMut};
use fresnel_physics::{Collider, Sensor};

use crate::{Position, Time};

/// Draws the shape of each collider and of each sensor where the frame draws its entity, between
/// the previous tick and the current one, while the debug drawing is shown.
pub(crate) fn draw_physics_shapes(
    mut debug: ResMut<DebugDraw>,
    mut colliders: Query<(&Position, &Collider)>,
    mut sensors: Query<(&Position, &Sensor)>,
    time: Res<Time>,
) {
    if !debug.is_visible() {
        return;
    }
    let alpha = time.alpha();
    for (position, collider) in &mut colliders {
        debug.collider(position.interpolate(alpha), collider);
    }
    for (position, sensor) in &mut sensors {
        debug.sensor(position.interpolate(alpha), sensor);
    }
}
