//! The post-processing volumes: the places of the world that set the post-processing effects,
//! and their blending around the point of the ground at the centre of the camera.

use fresnel_ecs::{Component, Entity, SerialiseMode, World};
use fresnel_math::{IsoProjection, Vec2, WorldPos};
use fresnel_spatial::{Position, SpatialIndex};
use serde::{Deserialize, Serialize};

use crate::{Bloom, Camera, ColorGrading, Exposure, PostProcess, RenderConfig, Vignette};

/// The weight of a volume by default: it applies fully.
const DEFAULT_WEIGHT: f32 = 1.0;

/// The shape of a [`PostProcessVolume`]: where on the ground plane it applies.
///
/// A local shape is centred on the [`Position`] of the entity of the volume, along the ground:
/// its height does not matter, since the volumes are tested at the point of the ground at the
/// centre of the camera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum VolumeShape {
    /// Applies everywhere, whatever the position of the camera. Its entity needs no position.
    #[default]
    Global,
    /// A rectangle along the axes of the world, `half_size` tiles from its centre along `x` and
    /// along `y`, such as a room or a cave.
    Rectangle {
        /// Half its size along `x` and along `y`, in tiles.
        half_size: Vec2,
    },
    /// A circle of `radius` tiles around its centre, such as the light around a fire.
    Circle {
        /// Its radius, in tiles.
        radius: f32,
    },
}

impl VolumeShape {
    /// How far `point` is from the shape centred on `centre`, along the ground: `0.0` inside it
    /// and on its edge.
    fn distance(self, centre: Vec2, point: Vec2) -> f32 {
        match self {
            Self::Global => 0.0,
            Self::Rectangle { half_size } => ((point - centre).abs() - half_size.abs())
                .max(Vec2::ZERO)
                .length(),
            Self::Circle { radius } => (point.distance(centre) - radius.max(0.0)).max(0.0),
        }
    }

    /// How far from its centre the shape reaches, along the ground: to the corners of a
    /// rectangle, to the edge of a circle.
    fn extent(self) -> f32 {
        match self {
            Self::Global => 0.0,
            Self::Rectangle { half_size } => half_size.length(),
            Self::Circle { radius } => radius.max(0.0),
        }
    }
}

/// A post-processing volume: a place of the world that sets the post-processing effects, as in
/// Unity and Unreal.
///
/// Each frame, the renderer blends the settings of the volumes that contain the point of the
/// ground at the centre of the [`Camera`] into the [`PostProcess`] of the frame. It starts from
/// the defaults, every effect turned off, and goes through the volumes from the lowest
/// [`priority`](Self::priority) to the highest: each one moves the settings it overrides
/// towards its own, by its weight. Its weight is its [`weight`](Self::weight) inside its
/// [`shape`](Self::shape), and fades to nothing [`blend_distance`](Self::blend_distance) tiles
/// beyond its edge. A volume of weight `1.0` sets its settings exactly, and those it leaves to
/// `None` keep the settings of the volumes below it.
///
/// A [`Global`](VolumeShape::Global) volume applies everywhere: a scene usually has one, of the
/// lowest priority, which sets the look of the whole scene, and local volumes above it change it
/// where they apply. A local volume is centred on the [`Position`] of its entity: one without a
/// position is left out. In a world that holds a [`SpatialIndex`], the local volumes are found
/// through it, up to [`RenderConfig::volume_reach`] from the camera.
///
/// It is part of the presentation, and snapshots leave it out. The formats of the ECS hold it
/// under the name `post_process_volume`; in a scene, the fields left out take their default
/// values, those of [`PostProcessVolume::default`], and the settings left out are not
/// overridden:
///
/// ```ron
/// "post_process_volume": (
///     shape: Circle(radius: 5.0),
///     priority: 1.0,
///     blend_distance: 2.0,
///     exposure: (ev: Some(0.5)),
///     color_grading: (temperature: Some(0.4), saturation: Some(0.1)),
/// ),
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostProcessVolume {
    /// Where it applies. Global by default.
    pub shape: VolumeShape,
    /// The order of the volumes: a volume of a higher priority applies over those of a lower
    /// one. Two volumes of the same priority apply in the order of their entities. `0.0` by
    /// default.
    pub priority: f32,
    /// How far beyond the edge of its shape its weight fades to nothing, in tiles. `0.0` by
    /// default: it stops at its edge.
    pub blend_distance: f32,
    /// How much it applies, from `0.0`, not at all, to `1.0`, fully, which a game can change to
    /// fade it in or out. `1.0` by default.
    pub weight: f32,
    /// The settings of the exposure it overrides.
    pub exposure: ExposureOverrides,
    /// The settings of the bloom it overrides.
    pub bloom: BloomOverrides,
    /// The settings of the colour grading it overrides.
    pub color_grading: ColorGradingOverrides,
    /// The settings of the vignette it overrides.
    pub vignette: VignetteOverrides,
}

impl Default for PostProcessVolume {
    /// A global volume of priority `0.0` and of weight `1.0`, which overrides no setting.
    fn default() -> Self {
        Self::new(VolumeShape::Global)
    }
}

impl Component for PostProcessVolume {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("post_process_volume");
}

impl PostProcessVolume {
    /// A volume of `shape`, of priority `0.0`, without blend distance and of weight `1.0`,
    /// which overrides no setting.
    #[must_use]
    pub fn new(shape: VolumeShape) -> Self {
        Self {
            shape,
            priority: 0.0,
            blend_distance: 0.0,
            weight: DEFAULT_WEIGHT,
            exposure: ExposureOverrides::default(),
            bloom: BloomOverrides::default(),
            color_grading: ColorGradingOverrides::default(),
            vignette: VignetteOverrides::default(),
        }
    }

    /// A global volume that overrides every setting with those of `post`.
    #[must_use]
    pub fn global(post: PostProcess) -> Self {
        Self::new(VolumeShape::Global).overriding(post)
    }

    /// The same volume, overriding every setting with those of `post`.
    #[must_use]
    pub fn overriding(self, post: PostProcess) -> Self {
        Self {
            exposure: ExposureOverrides::all(post.exposure),
            bloom: BloomOverrides::all(post.bloom),
            color_grading: ColorGradingOverrides::all(post.color_grading),
            vignette: VignetteOverrides::all(post.vignette),
            ..self
        }
    }

    /// The same volume, of `priority`.
    #[must_use]
    pub fn with_priority(self, priority: f32) -> Self {
        Self { priority, ..self }
    }

    /// The same volume, fading to nothing `blend_distance` tiles beyond its edge.
    #[must_use]
    pub fn with_blend_distance(self, blend_distance: f32) -> Self {
        Self {
            blend_distance,
            ..self
        }
    }

    /// The same volume, of `weight`.
    #[must_use]
    pub fn with_weight(self, weight: f32) -> Self {
        Self { weight, ..self }
    }

    /// How much it applies at `point` of the ground, its shape centred on `centre`: its weight,
    /// kept between `0.0` and `1.0`, fading to `0.0` over its blend distance beyond its edge.
    /// A weight that is not a number applies it not at all.
    fn weight_at(&self, centre: Vec2, point: Vec2) -> f32 {
        let weight = if self.weight.is_nan() {
            0.0
        } else {
            self.weight.clamp(0.0, 1.0)
        };
        let distance = self.shape.distance(centre, point);
        if distance <= 0.0 {
            weight
        } else if distance < self.blend_distance {
            weight * (1.0 - distance / self.blend_distance)
        } else {
            0.0
        }
    }

    /// How far from the centre of its shape it applies, along the ground.
    fn reach(&self) -> f32 {
        self.shape.extent() + self.blend_distance.max(0.0)
    }

    /// Moves the settings of `post` it overrides towards its own, by `weight`.
    fn blend_into(&self, post: &mut PostProcess, weight: f32) {
        self.exposure.blend_into(&mut post.exposure, weight);
        self.bloom.blend_into(&mut post.bloom, weight);
        self.color_grading
            .blend_into(&mut post.color_grading, weight);
        self.vignette.blend_into(&mut post.vignette, weight);
    }
}

/// A setting that blends from one value to another.
trait Blend: Copy + PartialEq {
    /// The value `weight` of the way from `self` to `to`: `self` for `0.0`, `to` for `1.0`.
    fn blend(self, to: Self, weight: f32) -> Self;
}

impl Blend for f32 {
    fn blend(self, to: Self, weight: f32) -> Self {
        // Exactly `to` at a weight of `1.0`. When they are equal, `to - self` is `0.0`, which
        // keeps `self` exactly, so that a setting left at its default stays turned off.
        if weight >= 1.0 {
            to
        } else {
            self + (to - self) * weight
        }
    }
}

impl Blend for [f32; 3] {
    fn blend(self, to: Self, weight: f32) -> Self {
        std::array::from_fn(|channel| self[channel].blend(to[channel], weight))
    }
}

impl Blend for [u8; 3] {
    /// Blends each channel of the sRGB colour, to the nearest byte.
    fn blend(self, to: Self, weight: f32) -> Self {
        std::array::from_fn(|channel| {
            let value = f32::from(self[channel]).blend(f32::from(to[channel]), weight);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a value between two bytes, rounded, is a byte"
            )]
            let byte = value.round() as u8;
            byte
        })
    }
}

/// The settings of the [`Exposure`] a [`PostProcessVolume`] overrides: those it leaves to `None`
/// keep the settings of the volumes below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExposureOverrides {
    /// The change of brightness, in stops (see [`Exposure::ev`]).
    pub ev: Option<f32>,
}

impl ExposureOverrides {
    /// Every setting of `exposure` overridden.
    #[must_use]
    pub fn all(exposure: Exposure) -> Self {
        Self {
            ev: Some(exposure.ev),
        }
    }

    /// Moves the settings of `exposure` it overrides towards its own, by `weight`.
    fn blend_into(self, exposure: &mut Exposure, weight: f32) {
        blend_setting(&mut exposure.ev, self.ev, weight);
    }
}

/// The settings of the [`Bloom`] a [`PostProcessVolume`] overrides: those it leaves to `None`
/// keep the settings of the volumes below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BloomOverrides {
    /// How much of the light that blooms is added (see [`Bloom::intensity`]).
    pub intensity: Option<f32>,
    /// The brightness from which a pixel blooms (see [`Bloom::threshold`]).
    pub threshold: Option<f32>,
    /// How gradually the pixels start to bloom (see [`Bloom::soft_knee`]).
    pub soft_knee: Option<f32>,
    /// How far the light spreads (see [`Bloom::scatter`]).
    pub scatter: Option<f32>,
    /// The colour of the light that blooms, in sRGB (see [`Bloom::color`]).
    pub color: Option<[u8; 3]>,
}

impl BloomOverrides {
    /// Every setting of `bloom` overridden.
    #[must_use]
    pub fn all(bloom: Bloom) -> Self {
        Self {
            intensity: Some(bloom.intensity),
            threshold: Some(bloom.threshold),
            soft_knee: Some(bloom.soft_knee),
            scatter: Some(bloom.scatter),
            color: Some(bloom.color),
        }
    }

    /// Moves the settings of `bloom` it overrides towards its own, by `weight`.
    fn blend_into(&self, bloom: &mut Bloom, weight: f32) {
        blend_setting(&mut bloom.intensity, self.intensity, weight);
        blend_setting(&mut bloom.threshold, self.threshold, weight);
        blend_setting(&mut bloom.soft_knee, self.soft_knee, weight);
        blend_setting(&mut bloom.scatter, self.scatter, weight);
        blend_setting(&mut bloom.color, self.color, weight);
    }
}

/// The settings of the [`ColorGrading`] a [`PostProcessVolume`] overrides: those it leaves to
/// `None` keep the settings of the volumes below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ColorGradingOverrides {
    /// The white balance, cooler or warmer (see [`ColorGrading::temperature`]).
    pub temperature: Option<f32>,
    /// The white balance, greener or more magenta (see [`ColorGrading::tint`]).
    pub tint: Option<f32>,
    /// The colour the image is multiplied by, in sRGB (see [`ColorGrading::filter`]).
    pub filter: Option<[u8; 3]>,
    /// How far the colours move away from a middle grey (see [`ColorGrading::contrast`]).
    pub contrast: Option<f32>,
    /// How colourful the image is (see [`ColorGrading::saturation`]).
    pub saturation: Option<f32>,
    /// What is added to each channel (see [`ColorGrading::lift`]).
    pub lift: Option<[f32; 3]>,
    /// The inverse of the power of each channel (see [`ColorGrading::gamma`]).
    pub gamma: Option<[f32; 3]>,
    /// What each channel is multiplied by (see [`ColorGrading::gain`]).
    pub gain: Option<[f32; 3]>,
}

impl ColorGradingOverrides {
    /// Every setting of `grading` overridden.
    #[must_use]
    pub fn all(grading: ColorGrading) -> Self {
        Self {
            temperature: Some(grading.temperature),
            tint: Some(grading.tint),
            filter: Some(grading.filter),
            contrast: Some(grading.contrast),
            saturation: Some(grading.saturation),
            lift: Some(grading.lift),
            gamma: Some(grading.gamma),
            gain: Some(grading.gain),
        }
    }

    /// Moves the settings of `grading` it overrides towards its own, by `weight`.
    fn blend_into(&self, grading: &mut ColorGrading, weight: f32) {
        blend_setting(&mut grading.temperature, self.temperature, weight);
        blend_setting(&mut grading.tint, self.tint, weight);
        blend_setting(&mut grading.filter, self.filter, weight);
        blend_setting(&mut grading.contrast, self.contrast, weight);
        blend_setting(&mut grading.saturation, self.saturation, weight);
        blend_setting(&mut grading.lift, self.lift, weight);
        blend_setting(&mut grading.gamma, self.gamma, weight);
        blend_setting(&mut grading.gain, self.gain, weight);
    }
}

/// The settings of the [`Vignette`] a [`PostProcessVolume`] overrides: those it leaves to `None`
/// keep the settings of the volumes below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VignetteOverrides {
    /// How far the vignette reaches into the screen (see [`Vignette::intensity`]).
    pub intensity: Option<f32>,
    /// How gradually it fades in (see [`Vignette::smoothness`]).
    pub smoothness: Option<f32>,
    /// The colour the edges fade towards, in sRGB (see [`Vignette::color`]).
    pub color: Option<[u8; 3]>,
}

impl VignetteOverrides {
    /// Every setting of `vignette` overridden.
    #[must_use]
    pub fn all(vignette: Vignette) -> Self {
        Self {
            intensity: Some(vignette.intensity),
            smoothness: Some(vignette.smoothness),
            color: Some(vignette.color),
        }
    }

    /// Moves the settings of `vignette` it overrides towards its own, by `weight`.
    fn blend_into(&self, vignette: &mut Vignette, weight: f32) {
        blend_setting(&mut vignette.intensity, self.intensity, weight);
        blend_setting(&mut vignette.smoothness, self.smoothness, weight);
        blend_setting(&mut vignette.color, self.color, weight);
    }
}

/// Moves `setting` towards `value`, by `weight`, when a volume overrides it.
fn blend_setting<T: Blend>(setting: &mut T, value: Option<T>, weight: f32) {
    if let Some(value) = value {
        *setting = setting.blend(value, weight);
    }
}

/// A volume that applies to the frame.
#[derive(Clone, Copy, Debug)]
struct Applied {
    /// The entity of the volume, which orders the volumes of the same priority.
    entity: Entity,
    /// How much it applies, above `0.0`.
    weight: f32,
    /// The volume.
    volume: PostProcessVolume,
}

/// Blends the post-processing volumes of a world, each frame, into the settings of its
/// post-processing.
pub(crate) struct VolumeBlend {
    /// The projection of the art, which gives the point of the ground at the centre of the
    /// camera.
    projection: IsoProjection,
    /// How far from the camera the local volumes are looked for through the spatial index.
    reach: f32,
    /// The volumes that apply to the frame, kept from one frame to the next.
    applied: Vec<Applied>,
    /// Whether a volume reaching further than `reach` has been logged.
    warned_reach: bool,
}

impl VolumeBlend {
    /// A blending for the renderer set up by `config`.
    pub(crate) fn new(config: &RenderConfig) -> Self {
        Self {
            projection: config.projection,
            reach: config.volume_reach,
            applied: Vec::new(),
            warned_reach: false,
        }
    }

    /// The settings of the post-processing of the frame of `world`: those of its volumes that
    /// contain the point of the ground at the centre of its camera, blended by priority.
    ///
    /// When `world` holds a [`SpatialIndex`], the local volumes are those of the entities it
    /// finds up to the reach of the volumes from that point; otherwise, every volume of `world`
    /// is looked at. The global volumes are always looked at. Without a camera, only the global
    /// volumes apply.
    pub(crate) fn blend(&mut self, world: &mut World) -> PostProcess {
        fresnel_profile::zone!("blend volumes");
        self.applied.clear();
        let point = world
            .query::<&Camera>()
            .next()
            .map(|camera| self.ground_at(camera.position));
        // The global volumes are found by a pass over every volume, which also says whether the
        // index has any local volume to find: without one, it is not asked.
        let mut local = false;
        for (entity, volume) in world.query::<(Entity, &PostProcessVolume)>() {
            if volume.shape == VolumeShape::Global {
                self.apply(entity, volume, Vec2::ZERO, Vec2::ZERO);
            } else {
                local = true;
            }
        }
        if local && let Some(point) = point {
            if let Some(index) = world.resource::<SpatialIndex>() {
                for entity in index.near(point, self.reach) {
                    // An entity despawned since the index was rebuilt has no volume any more.
                    if let (Some(volume), Some(position)) = (
                        world.get::<PostProcessVolume>(entity),
                        world.get::<Position>(entity),
                    ) && volume.shape != VolumeShape::Global
                    {
                        self.apply(entity, volume, ground(position.current), point);
                    }
                }
            } else {
                for (entity, volume, position) in
                    world.query::<(Entity, &PostProcessVolume, &Position)>()
                {
                    if volume.shape != VolumeShape::Global {
                        self.apply(entity, volume, ground(position.current), point);
                    }
                }
            }
        }
        self.applied.sort_unstable_by(|first, second| {
            first
                .volume
                .priority
                .total_cmp(&second.volume.priority)
                .then(first.entity.cmp(&second.entity))
        });
        let mut post = PostProcess::default();
        for applied in &self.applied {
            applied.volume.blend_into(&mut post, applied.weight);
        }
        post
    }

    /// Keeps `volume`, of `entity`, centred on `centre`, if it applies at `point`.
    fn apply(&mut self, entity: Entity, volume: &PostProcessVolume, centre: Vec2, point: Vec2) {
        if volume.shape != VolumeShape::Global && volume.reach() > self.reach && !self.warned_reach
        {
            fresnel_log::warn!(
                "a post-processing volume reaches {} tiles from its position, further than the \
                 volume reach of {}: it may not apply where it should",
                volume.reach(),
                self.reach,
            );
            self.warned_reach = true;
        }
        let weight = volume.weight_at(centre, point);
        if weight > 0.0 {
            self.applied.push(Applied {
                entity,
                weight,
                volume: *volume,
            });
        }
    }

    /// The point of the ground shown at the same place of the screen as `position`.
    fn ground_at(&self, position: WorldPos) -> Vec2 {
        let screen = self.projection.to_screen(position);
        ground(self.projection.to_world(screen, 0.0))
    }

    /// The volumes that applied to the last frame, in their order, and their weights.
    #[cfg(test)]
    fn applied(&self) -> impl Iterator<Item = (Entity, f32)> + '_ {
        self.applied
            .iter()
            .map(|applied| (applied.entity, applied.weight))
    }
}

/// The point of the ground plane under `position`.
fn ground(position: WorldPos) -> Vec2 {
    position.0.truncate()
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::TypeRegistry;

    use super::*;
    use crate::test_support::index_positions;

    const CIRCLE: VolumeShape = VolumeShape::Circle { radius: 2.0 };

    fn exposure(ev: f32) -> PostProcessVolume {
        PostProcessVolume {
            exposure: ExposureOverrides { ev: Some(ev) },
            ..PostProcessVolume::default()
        }
    }

    fn blend(config: &RenderConfig) -> VolumeBlend {
        VolumeBlend::new(config)
    }

    fn config() -> RenderConfig {
        RenderConfig::new(IsoProjection::new(Vec2::new(128.0, 64.0), 64.0))
    }

    /// A world whose camera shows the ground at `point` at the centre of the screen.
    fn world_at(point: Vec2) -> World {
        let mut world = World::new();
        world.spawn(Camera::new(WorldPos::new(point.x, point.y, 0.0)));
        world
    }

    fn ev(world: &mut World) -> f32 {
        blend(&config()).blend(world).exposure.ev
    }

    #[test]
    fn the_shapes_measure_the_distance_from_their_edge() {
        let rectangle = VolumeShape::Rectangle {
            half_size: Vec2::new(3.0, 1.0),
        };
        let centre = Vec2::new(10.0, 10.0);
        assert_eq!(rectangle.distance(centre, Vec2::new(12.0, 10.5)), 0.0);
        assert_eq!(rectangle.distance(centre, Vec2::new(13.0, 11.0)), 0.0);
        assert_eq!(rectangle.distance(centre, Vec2::new(15.0, 10.0)), 2.0);
        assert_eq!(rectangle.distance(centre, Vec2::new(10.0, 7.0)), 2.0);
        assert_eq!(rectangle.distance(centre, Vec2::new(16.0, 15.0)), 5.0);
        let flipped = VolumeShape::Rectangle {
            half_size: Vec2::new(-3.0, -1.0),
        };
        assert_eq!(flipped.distance(centre, Vec2::new(15.0, 10.0)), 2.0);

        assert_eq!(CIRCLE.distance(centre, Vec2::new(11.0, 11.0)), 0.0);
        assert_eq!(CIRCLE.distance(centre, Vec2::new(10.0, 15.0)), 3.0);
        assert_eq!(VolumeShape::Global.distance(centre, Vec2::splat(1e9)), 0.0);
    }

    #[test]
    fn the_weight_fades_over_the_blend_distance() {
        let volume = PostProcessVolume::new(CIRCLE).with_blend_distance(4.0);
        let at = |x: f32| volume.weight_at(Vec2::ZERO, Vec2::new(x, 0.0));
        assert_eq!(at(0.0), 1.0);
        assert_eq!(at(2.0), 1.0);
        assert_eq!(at(3.0), 0.75);
        assert_eq!(at(5.0), 0.25);
        assert_eq!(at(6.0), 0.0);
        assert_eq!(at(9.0), 0.0);

        let half = volume.with_weight(0.5);
        assert_eq!(half.weight_at(Vec2::ZERO, Vec2::ZERO), 0.5);
        assert_eq!(half.weight_at(Vec2::ZERO, Vec2::new(4.0, 0.0)), 0.25);
        let sharp = PostProcessVolume::new(CIRCLE);
        assert_eq!(sharp.weight_at(Vec2::ZERO, Vec2::new(2.0, 0.0)), 1.0);
        assert_eq!(sharp.weight_at(Vec2::ZERO, Vec2::new(2.01, 0.0)), 0.0);
        for weight in [-1.0, f32::NAN] {
            let off = sharp.with_weight(weight);
            assert_eq!(off.weight_at(Vec2::ZERO, Vec2::ZERO), 0.0);
        }
        assert_eq!(
            sharp.with_weight(3.0).weight_at(Vec2::ZERO, Vec2::ZERO),
            1.0
        );
    }

    #[test]
    fn a_world_without_volumes_has_no_post_processing() {
        let mut world = world_at(Vec2::ZERO);
        assert_eq!(blend(&config()).blend(&mut world), PostProcess::default());
    }

    #[test]
    fn a_global_volume_sets_its_settings_everywhere() {
        let post = PostProcess {
            exposure: Exposure { ev: 0.7 },
            bloom: Bloom {
                intensity: 0.4,
                color: [250, 200, 150],
                ..Bloom::default()
            },
            color_grading: ColorGrading {
                temperature: 0.3,
                gamma: [1.1, 0.9, 1.0],
                ..ColorGrading::default()
            },
            vignette: Vignette {
                intensity: 0.3,
                ..Vignette::default()
            },
        };
        for point in [Vec2::ZERO, Vec2::new(-500.0, 1e6)] {
            let mut world = world_at(point);
            world.spawn(PostProcessVolume::global(post));
            assert_eq!(blend(&config()).blend(&mut world), post);
        }
        // Without a camera, the global volumes still apply.
        let mut world = World::new();
        world.spawn(PostProcessVolume::global(post));
        world.spawn((
            Position::new(WorldPos::ZERO),
            PostProcessVolume {
                shape: CIRCLE,
                ..exposure(-3.0).with_priority(1.0)
            },
        ));
        assert_eq!(blend(&config()).blend(&mut world), post);
    }

    #[test]
    fn a_local_volume_applies_around_its_position_and_fades_out() {
        let volume = PostProcessVolume {
            shape: CIRCLE,
            ..exposure(-2.0).with_blend_distance(2.0)
        };
        let mut evs = Vec::new();
        for x in [10.0, 12.0, 13.0, 14.0, 20.0] {
            let mut world = world_at(Vec2::new(x, 5.0));
            world.spawn((Position::new(WorldPos::new(10.0, 5.0, 3.0)), volume));
            evs.push(ev(&mut world));
        }
        assert_eq!(evs, [-2.0, -2.0, -1.0, 0.0, 0.0]);
        // A local volume without a position applies nowhere.
        let mut world = world_at(Vec2::ZERO);
        world.spawn(volume);
        assert_eq!(ev(&mut world), 0.0);
    }

    #[test]
    fn the_volumes_are_tested_at_the_ground_under_the_centre_of_the_camera() {
        let config = config();
        let projection = config.projection;
        // A camera two units above `(4, 4)` is drawn 128 pixels higher on the screen, where the
        // ground two tiles back along `x` and `y` is drawn.
        let camera = WorldPos::new(4.0, 4.0, 2.0);
        let shown = projection.to_world(projection.to_screen(camera), 0.0);
        assert_eq!(shown, WorldPos::new(2.0, 2.0, 0.0));
        let mut world = World::new();
        world.spawn(Camera::new(camera));
        let small = VolumeShape::Circle { radius: 0.25 };
        let under = world.spawn((
            Position::new(WorldPos::new(4.0, 4.0, 0.0)),
            PostProcessVolume::new(small),
        ));
        let centre = world.spawn((Position::new(shown), PostProcessVolume::new(small)));
        let mut blend = blend(&config);
        blend.blend(&mut world);
        let applied: Vec<Entity> = blend.applied().map(|(entity, _)| entity).collect();
        assert_eq!(applied, [centre]);
        assert_ne!(applied, [under]);
    }

    #[test]
    fn volumes_apply_by_priority_over_those_below_them() {
        let mut world = world_at(Vec2::ZERO);
        let local = |volume: PostProcessVolume| {
            (
                Position::new(WorldPos::ZERO),
                PostProcessVolume {
                    shape: CIRCLE,
                    ..volume
                },
            )
        };
        // Spawned out of their order: the highest priority wins.
        world.spawn(local(exposure(3.0).with_priority(2.0)));
        world.spawn(PostProcessVolume::global(PostProcess {
            exposure: Exposure { ev: 1.0 },
            vignette: Vignette {
                intensity: 0.2,
                ..Vignette::default()
            },
            ..PostProcess::default()
        }));
        world.spawn(local(exposure(-1.0).with_priority(1.0)));
        let post = blend(&config()).blend(&mut world);
        assert_eq!(post.exposure.ev, 3.0);
        // The vignette, which no local volume overrides, keeps the setting of the global one.
        assert_eq!(post.vignette.intensity, 0.2);
    }

    #[test]
    fn a_volume_moves_the_settings_below_it_by_its_weight() {
        let mut world = world_at(Vec2::ZERO);
        world.spawn(PostProcessVolume::global(PostProcess {
            exposure: Exposure { ev: 2.0 },
            color_grading: ColorGrading {
                filter: [255, 255, 255],
                gain: [1.0, 2.0, 1.0],
                ..ColorGrading::default()
            },
            ..PostProcess::default()
        }));
        world.spawn((
            Position::new(WorldPos::ZERO),
            PostProcessVolume {
                shape: CIRCLE,
                color_grading: ColorGradingOverrides {
                    filter: Some([55, 155, 255]),
                    gain: Some([3.0, 2.0, 0.0]),
                    ..ColorGradingOverrides::default()
                },
                ..exposure(-2.0).with_priority(1.0).with_weight(0.25)
            },
        ));
        let post = blend(&config()).blend(&mut world);
        assert_eq!(post.exposure.ev, 1.0);
        assert_eq!(post.color_grading.filter, [205, 230, 255]);
        assert_eq!(post.color_grading.gain, [1.5, 2.0, 0.75]);
        // Settings neither volume overrides stay at their defaults, and their effect off.
        assert_eq!(post.color_grading.temperature, 0.0);
        assert_eq!(post.bloom, Bloom::default());
    }

    #[test]
    fn settings_blended_back_to_their_defaults_turn_their_effect_off() {
        let mut world = world_at(Vec2::ZERO);
        world.spawn(PostProcessVolume {
            color_grading: ColorGradingOverrides::all(ColorGrading::default()),
            ..exposure(0.0)
        });
        world.spawn(
            PostProcessVolume::global(PostProcess::default())
                .with_priority(1.0)
                .with_weight(0.3),
        );
        let post = blend(&config()).blend(&mut world);
        assert!(!post.exposure.is_on());
        assert!(!post.color_grading.is_on());
    }

    #[test]
    fn volumes_of_the_same_priority_apply_in_the_order_of_their_entities() {
        let mut world = world_at(Vec2::ZERO);
        let first = world.spawn(exposure(1.0).with_weight(0.5));
        let second = world.spawn(exposure(3.0).with_weight(0.5));
        let mut blend = blend(&config());
        // 0 towards 1 by half, then towards 3 by half.
        assert_eq!(blend.blend(&mut world).exposure.ev, 1.75);
        let applied: Vec<Entity> = blend.applied().map(|(entity, _)| entity).collect();
        assert_eq!(applied, [first, second]);
    }

    #[test]
    fn the_index_finds_the_volumes_a_scan_finds() {
        let mut world = World::new();
        let camera = world.spawn(Camera::default());
        world.spawn(exposure(0.5));
        for (x, y) in [
            (0.0, 0.0),
            (6.0, 2.0),
            (-5.0, 5.0),
            (30.0, 0.0),
            (-2.0, -9.0),
        ] {
            let shape = VolumeShape::Rectangle {
                half_size: Vec2::new(2.0, 3.0),
            };
            world.spawn((
                Position::new(WorldPos::new(x, y, 0.0)),
                PostProcessVolume {
                    shape,
                    priority: x,
                    ..exposure(y).with_blend_distance(4.0)
                },
            ));
        }
        let config = config();
        let mut scan = blend(&config);
        let mut indexed = blend(&config);
        for step in 0..60_u8 {
            let along = f32::from(step) - 20.0;
            let point = WorldPos::new(along, along * 0.3 - 4.0, 0.0);
            *world.get_mut::<Camera>(camera).unwrap() = Camera::new(point);
            world.remove_resource::<SpatialIndex>();
            let scanned = scan.blend(&mut world);
            index_positions(&mut world);
            let found = indexed.blend(&mut world);
            assert_eq!(scanned, found, "{point:?}");
            assert!(scan.applied().eq(indexed.applied()), "{point:?}");
        }
    }

    fn types() -> TypeRegistry {
        let mut types = TypeRegistry::new();
        types.register_component::<PostProcessVolume>();
        types
    }

    #[test]
    fn volumes_go_through_both_formats() {
        let volumes = [
            PostProcessVolume::global(PostProcess {
                exposure: Exposure { ev: -0.5 },
                ..PostProcess::default()
            }),
            PostProcessVolume {
                shape: VolumeShape::Rectangle {
                    half_size: Vec2::new(6.0, 4.0),
                },
                bloom: BloomOverrides {
                    color: Some([255, 120, 40]),
                    ..BloomOverrides::default()
                },
                ..exposure(1.5).with_priority(2.0).with_blend_distance(3.0)
            },
            PostProcessVolume {
                shape: CIRCLE,
                vignette: VignetteOverrides {
                    intensity: Some(0.4),
                    smoothness: None,
                    color: Some([20, 0, 0]),
                },
                ..PostProcessVolume::default().with_weight(0.5)
            },
        ];
        let mut world = World::new();
        for volume in volumes {
            world.spawn(volume);
        }
        let read = |world: &mut World| world.query::<&PostProcessVolume>().copied().collect();

        let text = world.to_text().unwrap();
        assert!(text.contains(r#""post_process_volume": ("#), "{text}");
        assert!(text.contains("ev: Some(1.5)"), "{text}");
        let mut copy = World::new();
        copy.read_text(&text, &types()).unwrap();
        let copied: Vec<PostProcessVolume> = read(&mut copy);
        assert_eq!(copied, volumes);

        let bytes = world.to_binary().unwrap();
        let mut copy = World::new();
        copy.read_binary(&bytes, &types()).unwrap();
        let copied: Vec<PostProcessVolume> = read(&mut copy);
        assert_eq!(copied, volumes);
    }

    #[test]
    fn the_fields_left_out_of_a_scene_take_their_defaults() {
        let text = r#"(entities: { 0: { "post_process_volume": (
            shape: Circle(radius: 5.0),
            exposure: (ev: Some(0.5)),
            color_grading: (temperature: Some(0.4), lift: Some((0.0, 0.0, 0.1))),
        ) } })"#;
        let mut world = World::new();
        world.read_text(text, &types()).unwrap();
        let volumes: Vec<PostProcessVolume> =
            world.query::<&PostProcessVolume>().copied().collect();
        let expected = PostProcessVolume {
            shape: VolumeShape::Circle { radius: 5.0 },
            color_grading: ColorGradingOverrides {
                temperature: Some(0.4),
                lift: Some([0.0, 0.0, 0.1]),
                ..ColorGradingOverrides::default()
            },
            ..exposure(0.5)
        };
        assert_eq!(volumes, [expected]);

        let unknown =
            r#"(entities: { 0: { "post_process_volume": (exposure: (stops: Some(1.0))) } })"#;
        assert!(World::new().read_text(unknown, &types()).is_err());
    }
}
