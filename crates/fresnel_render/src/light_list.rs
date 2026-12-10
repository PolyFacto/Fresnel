//! The frame's lights, ready for the GPU: point lights at their interpolated position, the brightest first, the
//! directional light and the ambient light the renderer uses.

use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use fresnel_app::{FrameTime, Position};
use fresnel_core::log::Level;
use fresnel_core::log_every;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Component, Entity, Query, Res, ResMut, Resource};

use crate::light::{AmbientLight, DirectionalLight, PointLight};

/// Interval between two warnings about the frame's lights, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);

/// What [`GpuPointLight::shadow_channel`] holds for a light casting no shadow this frame (`NO_SHADOW` in
/// `shaders/light_tiles.wgsl`).
pub(crate) const NO_SHADOW: u32 = u32::MAX;

/// A point light as the lighting shader reads it (`PointLight` in `shaders/light_tiles.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuPointLight {
    /// Where it stands this frame, meters.
    pub(crate) position: Vec3,
    /// Meters beyond which it lights nothing.
    pub(crate) range_m: f32,
    /// Luminous intensity, candelas, per color component.
    pub(crate) intensity_cd: Vec3,
    /// The channel of the shadow pass's images holding its shadows this frame, or [`NO_SHADOW`].
    pub(crate) shadow_channel: u32,
}

/// The frame's lights, a resource the presentation fills (system `render.lights`) and the renderer copies to the
/// GPU. Its buffer is kept from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct LightList {
    /// Every point light of the world, the brightest first ([`PointLightEntry::order`]).
    point_lights: Vec<PointLightEntry>,
    sun: Option<DirectionalLight>,
    ambient: AmbientLight,
}

/// A point light of the list, and where it ranks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PointLightEntry {
    /// Sorts the brightest first (the most lumens), then by entity index: the order never changes between frames
    /// while the lights stay as they are, so that the lights left out beyond the limits stay the same.
    order: u64,
    /// Its entity's index: who it is from frame to frame.
    pub(crate) id: u32,
    /// Whether it may cast shadows ([`PointLight::casts_shadows`]).
    pub(crate) casts_shadows: bool,
    /// As the GPU reads it, casting no shadow until the renderer gives it a channel.
    pub(crate) light: GpuPointLight,
}

impl PointLightEntry {
    fn new(entity: Entity, light: &PointLight, position: Vec3) -> Self {
        // The bits of a positive float grow with it: flipped, the brightest comes first.
        let brightness = light.intensity_lm.max(0.0).to_bits();
        Self {
            order: (u64::from(!brightness) << u32::BITS) | u64::from(entity.index()),
            id: entity.index(),
            casts_shadows: light.casts_shadows,
            light: GpuPointLight {
                position,
                range_m: light.range_m,
                intensity_cd: light.intensity_cd(),
                shadow_channel: NO_SHADOW,
            },
        }
    }
}

impl Resource for LightList {}

impl LightList {
    /// The frame's point lights, the brightest first.
    pub(crate) fn point_lights(&self) -> impl ExactSizeIterator<Item = &PointLightEntry> {
        self.point_lights.iter()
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
    /// tick to the current one, the brightest first.
    fn prepare(
        &mut self,
        points: &Query<'_, (Entity, &PointLight, &Position)>,
        suns: &Query<'_, (Entity, &DirectionalLight)>,
        ambients: &Query<'_, (Entity, &AmbientLight)>,
        interpolation: f32,
    ) {
        self.point_lights.clear();
        self.point_lights
            .extend(points.iter().map(|(entity, light, position)| {
                PointLightEntry::new(entity, light, position.interpolated(interpolation))
            }));
        self.point_lights.sort_unstable_by_key(|entry| entry.order);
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
    points: Query<(Entity, &PointLight, &Position)>,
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
        let lights: Vec<_> = prepare(&mut app)
            .point_lights()
            .map(|entry| entry.light)
            .collect();
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].position, Vec3::new(1.0, 0.0, 2.0));
        assert!((lights[0].range_m - 5.0).abs() < f32::EPSILON);
        assert_eq!(lights[0].intensity_cd, torch(5.0).intensity_cd());
    }

    #[test]
    fn point_lights_come_brightest_first_then_by_entity() {
        let mut app = app(CameraAngle::DIMETRIC);
        let candle = PointLight::new(Color::WHITE, 12.0, 1.0);
        let bulb = PointLight::new(Color::WHITE, 1_500.0, 1.0);
        let world = app.world_mut();
        for (x, light) in [
            (0.0, candle),
            (1.0, torch(1.0)),
            (2.0, bulb),
            (3.0, torch(1.0)),
        ] {
            world.spawn((Position::new(Vec3::X * x), light));
        }
        let order: Vec<f32> = prepare(&mut app)
            .point_lights()
            .map(|entry| entry.light.position.x)
            .collect();
        assert_eq!(order, [2.0, 1.0, 3.0, 0.0]);
    }

    #[test]
    fn thousands_of_point_lights_are_listed() {
        let mut app = app(CameraAngle::DIMETRIC);
        let count = 10_000;
        for index in 0..count {
            app.world_mut()
                .spawn((Position::new(Vec3::X * index as f32), torch(1.0)));
        }
        assert_eq!(prepare(&mut app).point_lights().len(), count);
    }

    #[test]
    fn point_lights_without_a_position_give_no_light() {
        let mut app = app(CameraAngle::DIMETRIC);
        app.world_mut().spawn((torch(1.0),));
        assert_eq!(prepare(&mut app).point_lights().len(), 0);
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
