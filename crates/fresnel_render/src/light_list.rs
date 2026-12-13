//! The frame's lights, ready for the GPU: point, spot and area lights at their interpolated position, in one list,
//! the brightest first (ADR 0079), the directional light and the ambient light the renderer uses.
//!
//! Each light reaches the GPU as three records, at the same index of three buffers: its bounding sphere, which the
//! culling alone reads; what the lighting reads of every light, 32 bytes as point lights were before spots; its shape,
//! which the lighting reads for spots and area lights, the culling for area lights. One 64-byte record for every light
//! was measured slowing point lights down, and so was one record for every light pointing to a spot's shape
//! (`docs/performance.md`).

use std::time::Duration;

use bytemuck::{Pod, Zeroable};
use fresnel_app::{FrameTime, Position};
use fresnel_core::log::Level;
use fresnel_core::log_every;
use fresnel_core::math::{Vec3, Vec4};
use fresnel_ecs::{Component, Entity, Query, Res, ResMut, Resource};

use crate::light::{AmbientLight, AreaLight, DirectionalLight, PointLight, SpotCone, SpotLight};
use crate::shadow_maps::PointMaps;

/// Interval between two warnings about the frame's lights, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(5);

/// The shadow channel of a light casting no shadow this frame, and the directional light's (`NO_SHADOW` in
/// `shaders/light_tiles.wgsl`).
pub(crate) const NO_SHADOW: u32 = u32::MAX;

/// Low bits of [`GpuLight::channel_and_kind`] holding the shadow channel, all set for none; the kind lies above
/// (`CHANNEL_BITS` and `CHANNEL_MASK` in `shaders/light_tiles.wgsl`).
const CHANNEL_BITS: u32 = 16;
const CHANNEL_MASK: u32 = (1 << CHANNEL_BITS) - 1;

/// The kinds of lights at a place of the world, as the shaders tell them apart (`LIGHT_POINT`, `LIGHT_SPOT` and
/// `LIGHT_AREA` in `shaders/light_tiles.wgsl`).
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LightKind {
    Point = 0,
    Spot = 1,
    Area = 2,
}

/// What the lighting reads of every light (`Light` in `shaders/light_tiles.wgsl`): 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuLight {
    /// Where it stands this frame, meters.
    pub(crate) position: Vec3,
    /// Meters beyond which it lights nothing.
    pub(crate) range_m: f32,
    /// Luminous intensity, candelas, per color component: a spot's before its cone masks it, an area light's along
    /// its normal.
    pub(crate) intensity_cd: Vec3,
    /// Its [`LightKind`] in the high bits; in the [`CHANNEL_BITS`] low ones, the channel of the shadow pass's images
    /// holding its shadows this frame, all set for none.
    channel_and_kind: u32,
}

impl GpuLight {
    /// A light of `kind` at `position`, reaching `range_m`, of `intensity_cd`, casting no shadow.
    fn new(kind: LightKind, position: Vec3, range_m: f32, intensity_cd: Vec3) -> Self {
        Self {
            position,
            range_m,
            intensity_cd,
            channel_and_kind: ((kind as u32) << CHANNEL_BITS) | CHANNEL_MASK,
        }
    }

    /// Casts its shadows in `channel` this frame ([`NO_SHADOW`] for none).
    pub(crate) fn set_shadow_channel(&mut self, channel: u32) {
        self.channel_and_kind = (self.channel_and_kind & !CHANNEL_MASK) | (channel & CHANNEL_MASK);
    }

    /// Its kind.
    pub(crate) fn kind(&self) -> LightKind {
        match self.channel_and_kind >> CHANNEL_BITS {
            0 => LightKind::Point,
            1 => LightKind::Spot,
            _ => LightKind::Area,
        }
    }

    /// The channel holding its shadows this frame, or [`NO_SHADOW`].
    #[cfg(test)]
    fn shadow_channel(&self) -> u32 {
        match self.channel_and_kind & CHANNEL_MASK {
            CHANNEL_MASK => NO_SHADOW,
            channel => channel,
        }
    }
}

/// A light's shape as the lighting reads it for spots and area lights (`LightShape` in
/// `shaders/light_tiles.wgsl`): 32 bytes, zeroes for a point light.
///
/// A spot's: its axis, the way it shines, and [`SpotCone::cos_half_angle`] in `first`, [`SpotCone::edge_scale`] in
/// `second.x`. An area light's: half its width and half its height, as vectors of the world from its center, in
/// `first` and `second`, their cross product facing its lit side.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuLightShape {
    first: Vec4,
    second: Vec4,
}

impl GpuLightShape {
    /// A spot's: `cone` around `axis`, a unit vector.
    fn spot(axis: Vec3, cone: SpotCone) -> Self {
        Self {
            first: axis.extend(cone.cos_half_angle),
            second: Vec4::new(cone.edge_scale, 0.0, 0.0, 0.0),
        }
    }

    /// An area light's: `half_width` and `half_height` from its center.
    fn area(half_width: Vec3, half_height: Vec3) -> Self {
        Self {
            first: half_width.extend(0.0),
            second: half_height.extend(0.0),
        }
    }

    /// A spot's axis and cone.
    fn spot_cone(&self) -> (Vec3, SpotCone) {
        let cone = SpotCone {
            cos_half_angle: self.first.w,
            edge_scale: self.second.x,
        };
        (self.first.truncate(), cone)
    }

    /// An area light's lit side: a unit vector.
    fn area_normal(&self) -> Vec3 {
        self.first
            .truncate()
            .cross(self.second.truncate())
            .normalize_or_zero()
    }
}

/// The frame's lights, a resource the presentation fills (system `render.lights`) and the renderer copies to the
/// GPU. Its buffer is kept from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct LightList {
    /// Every point, spot and area light of the world: the point lights, then the spot lights, then the area lights.
    lights: Vec<LightEntry>,
    /// Each light's [`LightEntry::rank`] and index in [`lights`](Self::lights), the brightest first: sorting these
    /// rather than the entries moves 16 bytes a light, not a hundred.
    order: Vec<(u64, u32)>,
    sun: Option<DirectionalLight>,
    ambient: AmbientLight,
}

/// Who a light is from frame to frame: its entity, and its kind, an entity holding a light of each kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct LightId {
    pub(crate) entity: u32,
    pub(crate) kind: LightKind,
}

/// A light of the list, and where it ranks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LightEntry {
    /// Sorts the brightest first (the most lumens, comparable across kinds: a spot's are the bulb's it masks, an area
    /// light's those it sends out), then by entity index, then by kind for the lights of one entity (in their order in
    /// [`LightList::lights`]): the order never changes between frames while the lights stay as they are, so that the
    /// lights left out beyond the limits stay the same.
    rank: u64,
    pub(crate) id: LightId,
    /// Whether it may cast shadows.
    pub(crate) casts_shadows: bool,
    /// As the GPU reads it, casting no shadow until the renderer gives it a channel.
    pub(crate) light: GpuLight,
    pub(crate) shape: GpuLightShape,
    /// A sphere holding what it lights: its center, and its radius in `w`.
    pub(crate) sphere: Vec4,
}

impl LightEntry {
    /// The point light of entity index `entity` at `position`.
    pub(crate) fn point(entity: u32, light: &PointLight, position: Vec3) -> Self {
        let id = LightId {
            entity,
            kind: LightKind::Point,
        };
        Self {
            casts_shadows: light.casts_shadows,
            ..Self::new(
                id,
                light.intensity_lm,
                position,
                light.range_m,
                light.intensity_cd(),
            )
        }
    }

    /// The spot light of entity index `entity` at `position`.
    pub(crate) fn spot(entity: u32, light: &SpotLight, position: Vec3) -> Self {
        let id = LightId {
            entity,
            kind: LightKind::Spot,
        };
        let cone = light.cone();
        let axis = light.aim();
        let (center, radius) = cone.bounds(position, axis, light.range_m);
        Self {
            casts_shadows: light.casts_shadows,
            shape: GpuLightShape::spot(axis, cone),
            sphere: center.extend(radius),
            ..Self::new(
                id,
                light.intensity_lm,
                position,
                light.range_m,
                light.intensity_cd(),
            )
        }
    }

    /// The area light of entity index `entity` centered on `position`: its range around the rectangle, within its
    /// range plus half its diagonal of its center.
    pub(crate) fn area(entity: u32, light: &AreaLight, position: Vec3) -> Self {
        let id = LightId {
            entity,
            kind: LightKind::Area,
        };
        let (half_width, half_height) = light.half_sides();
        let half_diagonal = (half_width + half_height).length();
        Self {
            casts_shadows: light.casts_shadows,
            shape: GpuLightShape::area(half_width, half_height),
            sphere: position.extend(light.range_m + half_diagonal),
            ..Self::new(
                id,
                light.intensity_lm,
                position,
                light.range_m,
                light.intensity_cd(),
            )
        }
    }

    /// The light `id` of `intensity_lm` (by which it ranks) at `position`, reaching `range_m`, of `intensity_cd`,
    /// casting no shadow, shining all around.
    fn new(
        id: LightId,
        intensity_lm: f32,
        position: Vec3,
        range_m: f32,
        intensity_cd: Vec3,
    ) -> Self {
        // The bits of a positive float grow with it: flipped, the brightest comes first.
        let brightness = !intensity_lm.max(0.0).to_bits();
        Self {
            rank: (u64::from(brightness) << u32::BITS) | u64::from(id.entity),
            id,
            casts_shadows: false,
            light: GpuLight::new(id.kind, position, range_m, intensity_cd),
            shape: GpuLightShape::default(),
            sphere: position.extend(range_m),
        }
    }

    /// The share of its [`intensity_cd`](GpuLight::intensity_cd) it sends towards `direction`, a unit vector from
    /// it: 1 for a point light, its cone's mask for a spot, the cosine from its normal for an area light (0 behind
    /// it).
    pub(crate) fn share_towards(&self, direction: Vec3) -> f32 {
        match self.id.kind {
            LightKind::Point => 1.0,
            LightKind::Spot => {
                let (axis, cone) = self.shape.spot_cone();
                cone.mask(axis.dot(direction))
            }
            LightKind::Area => self.shape.area_normal().dot(direction).max(0.0),
        }
    }

    /// How it casts shadows from its position: the maps it casts through, and the meters from its position they
    /// reach, as far as it lights: an area light's range from its rectangle, plus half its diagonal.
    pub(crate) fn shadow_maps(&self) -> (PointMaps, f32) {
        match self.id.kind {
            LightKind::Point => (PointMaps::Cube { front: None }, self.light.range_m),
            LightKind::Spot => {
                let (axis, cone) = self.shape.spot_cone();
                (
                    PointMaps::spot(axis, cone.cos_half_angle),
                    self.light.range_m,
                )
            }
            // Its sphere is centered on it, its range plus half its diagonal across.
            LightKind::Area => (
                PointMaps::Cube {
                    front: Some(self.shape.area_normal()),
                },
                self.sphere.w,
            ),
        }
    }

    /// Its sphere as the culling reads it (`light_spheres` in `shaders/light_culling.wgsl`): an area light's radius
    /// negative, telling the culling to read its shape and leave out what lies behind its lit side.
    pub(crate) fn culled_sphere(&self) -> Vec4 {
        match self.id.kind {
            LightKind::Point | LightKind::Spot => self.sphere,
            LightKind::Area => self.sphere.truncate().extend(-self.sphere.w),
        }
    }
}

impl Resource for LightList {}

impl LightList {
    /// The frame's point, spot and area lights, the brightest first.
    pub(crate) fn lights(&self) -> impl ExactSizeIterator<Item = &LightEntry> {
        self.order
            .iter()
            .map(|&(_, index)| &self.lights[index as usize])
    }

    /// The directional light, if the world has one.
    pub(crate) fn sun(&self) -> Option<&DirectionalLight> {
        self.sun.as_ref()
    }

    /// The ambient light: the world's, or the default one.
    pub(crate) fn ambient(&self) -> &AmbientLight {
        &self.ambient
    }

    /// Sets the list to the lights of the world, point, spot and area lights at `interpolation` of the way from the
    /// previous tick to the current one, the brightest first.
    fn prepare(
        &mut self,
        points: &Query<'_, (Entity, &PointLight, &Position)>,
        spots: &Query<'_, (Entity, &SpotLight, &Position)>,
        areas: &Query<'_, (Entity, &AreaLight, &Position)>,
        suns: &Query<'_, (Entity, &DirectionalLight)>,
        ambients: &Query<'_, (Entity, &AmbientLight)>,
        interpolation: f32,
    ) {
        self.lights.clear();
        self.lights
            .extend(points.iter().map(|(entity, light, position)| {
                LightEntry::point(entity.index(), light, position.interpolated(interpolation))
            }));
        self.lights
            .extend(spots.iter().map(|(entity, light, position)| {
                LightEntry::spot(entity.index(), light, position.interpolated(interpolation))
            }));
        self.lights
            .extend(areas.iter().map(|(entity, light, position)| {
                LightEntry::area(entity.index(), light, position.interpolated(interpolation))
            }));
        self.order.clear();
        self.order
            .extend(self.lights.iter().enumerate().map(|(index, entry)| {
                let index = u32::try_from(index).expect("fewer lights than `u32::MAX`");
                (entry.rank, index)
            }));
        self.order.sort_unstable();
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
    spots: Query<(Entity, &SpotLight, &Position)>,
    areas: Query<(Entity, &AreaLight, &Position)>,
    suns: Query<(Entity, &DirectionalLight)>,
    ambients: Query<(Entity, &AmbientLight)>,
    time: Res<FrameTime>,
    mut list: ResMut<LightList>,
) {
    list.prepare(
        &points,
        &spots,
        &areas,
        &suns,
        &ambients,
        time.interpolation(),
    );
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
    fn lights_shine_between_the_previous_tick_and_the_current_one() {
        let mut app = app(CameraAngle::DIMETRIC);
        let world = app.world_mut();
        let light = world.spawn((Position::new(Vec3::ZERO), torch(5.0)));
        let spot = world.spawn((
            Position::new(Vec3::ZERO),
            SpotLight::new(Color::WHITE, 1.0, 5.0),
        ));
        for entity in [light, spot] {
            app.world_mut()
                .get_mut::<Position>(entity)
                .expect("alive")
                .current = Vec3::new(2.0, 0.0, 4.0);
        }
        let lights: Vec<_> = prepare(&mut app)
            .lights()
            .map(|entry| entry.light)
            .collect();
        assert_eq!(lights.len(), 2);
        assert_eq!(lights[1].position, Vec3::new(1.0, 0.0, 2.0));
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
            .lights()
            .map(|entry| entry.light.position.x)
            .collect();
        assert_eq!(order, [2.0, 1.0, 3.0, 0.0]);
    }

    #[test]
    fn spot_and_area_lights_take_their_place_among_point_lights_by_their_lumens() {
        let mut app = app(CameraAngle::DIMETRIC);
        let world = app.world_mut();
        world.spawn((Position::new(Vec3::X), torch(1.0)));
        world.spawn((
            Position::new(Vec3::Y),
            SpotLight::new(Color::WHITE, 1_500.0, 1.0),
        ));
        // Every kind on one entity, as bright: the point light first, then the spot, then the area light.
        world.spawn((
            Position::new(Vec3::Z),
            AreaLight::new(Color::WHITE, 12.0, 1.0, 1.0, 1.0),
            SpotLight::new(Color::WHITE, 12.0, 1.0),
            PointLight::new(Color::WHITE, 12.0, 1.0),
        ));
        let lights: Vec<_> = prepare(&mut app).lights().copied().collect();
        let kinds: Vec<_> = lights.iter().map(|entry| entry.id.kind).collect();
        assert_eq!(
            kinds,
            [
                LightKind::Spot,
                LightKind::Point,
                LightKind::Point,
                LightKind::Spot,
                LightKind::Area
            ]
        );
        assert_eq!(lights[2].id.entity, lights[4].id.entity);
        assert_ne!(lights[2].id, lights[3].id);
        assert_eq!(lights[0].light.position, Vec3::Y);
    }

    #[test]
    fn a_spot_light_reaches_the_gpu_with_its_cone() {
        let spot = SpotLight::new(Color::new(1.0, 0.5, 0.0), 800.0, 6.0)
            .with_cone(1.0, 0.3)
            .aimed(0.5, -0.7);
        let at = Vec3::new(1.0, 2.0, 3.0);
        let entry = LightEntry::spot(1, &spot, at);
        assert_eq!(entry.light.intensity_cd, spot.intensity_cd());
        for direction in [spot.aim(), Vec3::X, Vec3::new(0.3, 0.2, -0.9).normalize()] {
            assert!(
                (entry.share_towards(direction) - spot.cone_mask(direction)).abs() < f32::EPSILON
            );
        }
        let (center, radius) = spot.cone().bounds(at, spot.aim(), 6.0);
        assert_eq!(entry.sphere, center.extend(radius));
        assert_eq!(entry.culled_sphere(), entry.sphere);

        let point = LightEntry::point(2, &torch(5.0), at);
        assert!((point.share_towards(Vec3::X) - 1.0).abs() < f32::EPSILON);
        assert_eq!(point.sphere, at.extend(5.0));
    }

    #[test]
    fn an_area_light_reaches_the_gpu_with_its_rectangle() {
        // A window of 2 × 1 m facing +X, reaching 3 m from its rectangle.
        let window = AreaLight::new(Color::WHITE, 1_000.0, 3.0, 2.0, 1.0)
            .aimed(std::f32::consts::FRAC_PI_2, 0.0);
        let at = Vec3::new(1.0, 2.0, 3.0);
        let entry = LightEntry::area(1, &window, at);
        assert_eq!(entry.light.intensity_cd, window.intensity_cd());
        assert_eq!(entry.light.position, at);
        // Lit on one side, as the cosine from its normal.
        assert!((entry.share_towards(Vec3::X) - 1.0).abs() < 1e-6);
        assert!((entry.share_towards(Vec3::new(0.6, 0.8, 0.0)) - 0.6).abs() < 1e-6);
        assert!(entry.share_towards(Vec3::NEG_X).abs() < f32::EPSILON);
        // Its sphere reaches its range beyond its corners, and the culling reads its lit side.
        let half_diagonal = (1.0_f32 + 0.25).sqrt();
        assert!((entry.sphere.w - (3.0 + half_diagonal)).abs() < 1e-6);
        assert_eq!(entry.culled_sphere(), at.extend(-entry.sphere.w));
    }

    #[test]
    fn a_light_s_shadow_channel_keeps_its_kind() {
        let mut light =
            LightEntry::spot(1, &SpotLight::new(Color::WHITE, 1.0, 1.0), Vec3::ZERO).light;
        assert_eq!(light.shadow_channel(), NO_SHADOW);
        light.set_shadow_channel(3);
        assert_eq!(light.shadow_channel(), 3);
        light.set_shadow_channel(NO_SHADOW);
        assert_eq!(light.shadow_channel(), NO_SHADOW);
        assert_eq!(light.kind(), LightKind::Spot);
    }

    #[test]
    fn thousands_of_point_lights_are_listed() {
        let mut app = app(CameraAngle::DIMETRIC);
        let count = 10_000;
        for index in 0..count {
            app.world_mut()
                .spawn((Position::new(Vec3::X * index as f32), torch(1.0)));
        }
        assert_eq!(prepare(&mut app).lights().len(), count);
    }

    #[test]
    fn lights_without_a_position_give_no_light() {
        let mut app = app(CameraAngle::DIMETRIC);
        app.world_mut().spawn((torch(1.0),));
        app.world_mut()
            .spawn((SpotLight::new(Color::WHITE, 800.0, 1.0),));
        app.world_mut()
            .spawn((AreaLight::new(Color::WHITE, 800.0, 1.0, 1.0, 1.0),));
        assert_eq!(prepare(&mut app).lights().len(), 0);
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
