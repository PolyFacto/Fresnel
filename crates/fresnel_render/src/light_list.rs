//! The frame's lights, ready for the GPU: point lights at their interpolated position, the directional light and
//! the ambient light the renderer uses.

use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use fresnel_app::{FrameTime, Position};
use fresnel_core::log::Level;
use fresnel_core::log_every;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Component, Entity, Query, Res, ResMut, Resource};

use crate::light::{AmbientLight, DirectionalLight, PointLight};

/// Point lights the lighting pass evaluates at each pixel, at most: every pixel pays for each, until tiled
/// light culling ([issue #78](https://github.com/PolyFacto/Fresnel/issues/78)). Measured in
/// `docs/performance.md#deferred-lighting-77-december-2026`.
pub(crate) const MAX_POINT_LIGHTS: usize = 64;

/// Interval between two warnings about the frame's lights, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);

/// A point light as the lighting shader reads it (`PointLight` in `shaders/lighting.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuPointLight {
    /// Where it stands this frame, meters.
    pub(crate) position: Vec3,
    /// Meters beyond which it lights nothing.
    pub(crate) range_m: f32,
    /// Luminous intensity, candelas, per color component.
    pub(crate) intensity_cd: Vec3,
    /// Pads the light to whole `vec4`s.
    padding: f32,
}

/// The frame's lights, a resource the presentation fills (system `render.lights`) and the renderer copies to the
/// GPU. Its buffer is kept from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct LightList {
    point_lights: Vec<GpuPointLight>,
    sun: Option<DirectionalLight>,
    ambient: AmbientLight,
}

impl Resource for LightList {}

impl LightList {
    /// The frame's point lights, [`MAX_POINT_LIGHTS`] at most.
    pub(crate) fn point_lights(&self) -> &[GpuPointLight] {
        &self.point_lights
    }

    /// The directional light, if the world has one.
    pub(crate) fn sun(&self) -> Option<&DirectionalLight> {
        self.sun.as_ref()
    }

    /// The ambient light: the world's, or the default one.
    pub(crate) fn ambient(&self) -> &AmbientLight {
        &self.ambient
    }

    /// Sets the list to the lights of the world, point lights at `interpolation` of the way from the previous
    /// tick to the current one. Beyond [`MAX_POINT_LIGHTS`], the first ones found are kept, with a warning.
    fn prepare(
        &mut self,
        points: &Query<'_, (&PointLight, &Position)>,
        suns: &Query<'_, (Entity, &DirectionalLight)>,
        ambients: &Query<'_, (Entity, &AmbientLight)>,
        interpolation: f32,
    ) {
        self.point_lights.clear();
        self.point_lights.extend(
            points
                .iter()
                .take(MAX_POINT_LIGHTS)
                .map(|(light, position)| GpuPointLight {
                    position: position.interpolated(interpolation),
                    range_m: light.range_m,
                    intensity_cd: light.intensity_cd(),
                    padding: 0.0,
                }),
        );
        if self.point_lights.len() == MAX_POINT_LIGHTS {
            let count = points.iter().count();
            if count > MAX_POINT_LIGHTS {
                log_every!(
                    REPORT_INTERVAL,
                    Level::Warn,
                    "{count} point lights, only {MAX_POINT_LIGHTS} lighting the frame: the most the lighting \
                     pass takes until tiled light culling"
                );
            }
        }
        self.sun = the_one(suns, "directional lights");
        self.ambient = the_one(ambients, "ambient lights").unwrap_or_default();
    }
}

/// The component of `lights` the renderer uses, if any: that of the entity of the smallest index, so that the
/// choice does not change from frame to frame while they stay. Several are reported, as `kind`.
fn the_one<T: Component + Copy>(lights: &Query<'_, (Entity, &T)>, kind: &str) -> Option<T> {
    let mut chosen: Option<(Entity, T)> = None;
    let mut count = 0_usize;
    for (entity, light) in lights.iter() {
        count += 1;
        if chosen.is_none_or(|(first, _)| entity.index() < first.index()) {
            chosen = Some((entity, *light));
        }
    }
    if count > 1 {
        log_every!(
            REPORT_INTERVAL,
            Level::Warn,
            "{count} {kind} in the world: only one is used"
        );
    }
    chosen.map(|(_, light)| light)
}

/// The presentation system `render.lights`: fills the [`LightList`] with the world's lights as the frame shows
/// them.
pub(crate) fn prepare_lights(
    points: Query<(&PointLight, &Position)>,
    suns: Query<(Entity, &DirectionalLight)>,
    ambients: Query<(Entity, &AmbientLight)>,
    time: Res<FrameTime>,
    mut list: ResMut<LightList>,
) {
    list.prepare(&points, &suns, &ambients, time.interpolation());
}

#[cfg(test)]
mod tests {
    use fresnel_app::App;

    use super::*;
    use crate::camera::CameraAngle;
    use crate::color::Color;
    use crate::test_support::{HALF_TICK, app, frame, jobs};

    /// Runs a frame of `app` drawn halfway between two ticks; returns the lights it prepared.
    fn prepare(app: &mut App) -> &LightList {
        frame(app, HALF_TICK, &jobs());
        app.world()
            .resource::<LightList>()
            .expect("added with the systems")
    }

    fn torch(range_m: f32) -> PointLight {
        PointLight::new(Color::WHITE, 800.0, range_m)
    }

    #[test]
    fn point_lights_shine_between_the_previous_tick_and_the_current_one() {
        let mut app = app(CameraAngle::DIMETRIC);
        let light = app
            .world_mut()
            .spawn((Position::new(Vec3::ZERO), torch(5.0)));
        app.world_mut()
            .get_mut::<Position>(light)
            .expect("alive")
            .current = Vec3::new(2.0, 0.0, 4.0);
        let lights = prepare(&mut app).point_lights();
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].position, Vec3::new(1.0, 0.0, 2.0));
        assert!((lights[0].range_m - 5.0).abs() < f32::EPSILON);
        assert_eq!(lights[0].intensity_cd, torch(5.0).intensity_cd());
    }

    #[test]
    fn point_lights_beyond_the_most_are_left_out() {
        let mut app = app(CameraAngle::DIMETRIC);
        for index in 0..MAX_POINT_LIGHTS + 10 {
            app.world_mut()
                .spawn((Position::new(Vec3::X * index as f32), torch(1.0)));
        }
        app.world_mut().spawn((torch(1.0),));
        assert_eq!(prepare(&mut app).point_lights().len(), MAX_POINT_LIGHTS);
    }

    #[test]
    fn point_lights_without_a_position_give_no_light() {
        let mut app = app(CameraAngle::DIMETRIC);
        app.world_mut().spawn((torch(1.0),));
        assert!(prepare(&mut app).point_lights().is_empty());
    }

    #[test]
    fn the_first_directional_and_ambient_lights_are_used() {
        let mut app = app(CameraAngle::DIMETRIC);
        assert_eq!(prepare(&mut app).sun(), None);
        assert_eq!(*prepare(&mut app).ambient(), AmbientLight::default());

        let night = AmbientLight {
            illuminance_lux: 0.01,
            ..AmbientLight::default()
        };
        let moon = DirectionalLight {
            illuminance_lux: 0.3,
            ..DirectionalLight::default()
        };
        let world = app.world_mut();
        let first = world.spawn((night, moon));
        world.spawn((AmbientLight::default(), DirectionalLight::default()));
        assert_eq!(prepare(&mut app).sun(), Some(&moon));
        assert_eq!(*prepare(&mut app).ambient(), night);

        app.world_mut().despawn(first).expect("alive");
        assert_eq!(prepare(&mut app).sun(), Some(&DirectionalLight::default()));
    }
}
