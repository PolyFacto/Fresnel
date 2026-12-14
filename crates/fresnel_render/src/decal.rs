//! Decals (ADR 0081): marks laid on the world through a box, changing the look of the sprites under them after
//! they filled the G-buffer; their life, aged and capped at each tick of the simulation.

use std::cmp::Ordering;

use fresnel_app::SimulationTime;
use fresnel_assets::{Handle, PackedSprite};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_ecs::{
    Commands, Component, Entity, Query, Res, ResMut, Resource, With, Without, World,
};
use serde::{Deserialize, Serialize};

use crate::drawn_sprite::DrawnSprite;
use crate::light::{STRAIGHT_DOWN, heading_elevation_direction, heading_right};
use crate::sprite_sheet::SpriteSheets;

/// A mark laid on the world: an entity with a [`Position`](fresnel_app::Position), the center of a box, and a
/// `Decal`, whose image the box projects along its aim onto the sprites taking decals. Each pixel of them inside
/// the box takes the decal's base color, roughness, metallic and ambient occlusion as its coverage says, its relief
/// laid over the surface's (from Medium up), and glows with its emission: the lighting, the shadows, the fog and the
/// bloom then treat it as the surface. It changes neither the surface's depth nor its motion.
///
/// Its image is a packed sprite rendered from straight above (pack setting `decal: true`, ADR 0081): the box is as
/// wide and long as the image in meters, times its [`scale`](Self::scale), and [`depth_m`](Self::depth_m) deep
/// along its aim, half before its center, half beyond.
///
/// ```
/// use fresnel_app::Position;
/// use fresnel_assets::Handle;
/// use fresnel_core::math::Vec3;
/// use fresnel_ecs::World;
/// use fresnel_render::Decal;
///
/// let mut world = World::new();
/// let scorch = Handle::from_index(0);
/// // A scorch mark at the foot of a wall standing towards +Y: aimed at it, 45° down, so that it covers the floor
/// // and climbs the wall; gone after 20 seconds, fading out over the last 2.
/// let mark = Decal {
///     lifetime_secs: Some(20.0),
///     fade_out_secs: 2.0,
///     ..Decal::new(scorch).aimed(0.0, -45_f32.to_radians())
/// };
/// world.spawn((Position::new(Vec3::new(3.0, 1.5, 0.0)), mark));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decal {
    /// Its image: a packed sprite rendered as a decal. While it loads, the decal shows nothing; a packed sprite
    /// that is no decal's image is not drawn, with a warning.
    pub sprite: Handle<PackedSprite>,
    /// Where the box projects the image, in radians, as a spot light shines: a compass heading seen from above, 0
    /// towards +Y, π/2 towards +X. Laid flat, the image's top faces it.
    pub aim_heading: f32,
    /// How high the box projects above the horizon, in radians: −π/2 straight down (the default), 0 level, the image
    /// then standing upright, its top up.
    pub aim_elevation: f32,
    /// The image's size against its size in Blender, above 0.
    pub scale: f32,
    /// How far the box reaches along its aim, in meters, above 0: half before its center, half beyond.
    pub depth_m: f32,
    /// How much of the surface the decal covers where its image is opaque, from 0 to 1.
    pub opacity: f32,
    /// How much of each of its layers it lays over the surface's.
    pub layers: DecalLayers,
    /// How bright its emission layer glows where white, in candelas per square meter, as a sprite's
    /// [`emission_nits`](crate::AnimatedSprite::emission_nits): 0, none, by default. Emission adds to the
    /// surface's.
    pub emission_nits: f32,
    /// Seconds it takes to appear once placed, from nothing to its opacity: 0 shows it at once.
    pub fade_in_secs: f32,
    /// Seconds it lasts before fading out, then removed with its entity: `None` keeps it until the game removes it,
    /// and leaves it out of the [`DecalLimit`].
    pub lifetime_secs: Option<f32>,
    /// Seconds it takes to fade out at the end of its life, or when the [`DecalLimit`] removes it: 0 removes it at
    /// once.
    pub fade_out_secs: f32,
}

impl Component for Decal {}

/// How much of each layer of a [`Decal`]'s image it lays over the surface's, each from 0 to 1 (1 by default): a
/// puddle may keep most of the floor's color and bring its smoothness and its flat normal, a crack mostly its
/// relief.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DecalLayers {
    /// The base color.
    pub albedo: f32,
    /// The relief, laid over the surface's: ignored where the quality keeps decals flat
    /// ([`RenderQuality::decal_relief`](crate::RenderQuality::decal_relief)).
    pub normal: f32,
    /// The ambient occlusion, the roughness and the metallic.
    pub orm: f32,
}

impl DecalLayers {
    /// Every layer whole.
    pub const ALL: Self = Self {
        albedo: 1.0,
        normal: 1.0,
        orm: 1.0,
    };
}

impl Default for DecalLayers {
    /// [`ALL`](Self::ALL).
    fn default() -> Self {
        Self::ALL
    }
}

/// The box of a [`Decal`] in the world: its center and three half sides, each the way the image's width, the
/// image's height and the aim run, as long as half the box along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecalBox {
    /// Its center, in meters.
    pub center: Vec3,
    /// Half its side along the image's width, in meters, towards the image's right.
    pub half_width: Vec3,
    /// Half its side along the image's height, in meters, towards the image's top.
    pub half_height: Vec3,
    /// Half its side along the aim, in meters, the way the image is projected.
    pub half_depth: Vec3,
}

/// A decal's image as its box needs it, at its size in Blender: what [`decal_image`] gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecalImage {
    /// Its width and height, in meters.
    pub size_m: Vec2,
    /// Where its center lies from its anchor, the point at the decal's position, in meters, right and up the image.
    pub offset_m: Vec2,
}

impl DecalImage {
    /// The image `drawn` shows.
    pub(crate) fn of(drawn: &DrawnSprite) -> Self {
        Self {
            size_m: drawn.size,
            offset_m: (Vec2::splat(0.5) - drawn.anchor) * drawn.size,
        }
    }
}

/// The image of the decals showing `sprite` in `world`, once its packed sprite is ready; `None` until then, if it
/// failed, or if it is not a decal's image. What the editor sizes a decal's box from.
#[must_use]
pub fn decal_image(world: &World, sprite: Handle<PackedSprite>) -> Option<DecalImage> {
    let sheet = world.resource::<SpriteSheets>()?.decal_of(sprite)?;
    Some(DecalImage::of(sheet.frame))
}

impl Decal {
    /// Default [`depth_m`](Self::depth_m): a meter, half before the center, half beyond.
    pub const DEFAULT_DEPTH_M: f32 = 1.0;

    /// A decal showing `sprite`, laid flat (projected straight down), its image's top towards +Y, at its size in
    /// Blender, a meter deep, its layers whole, without glow; it appears at once and stays until removed.
    #[must_use]
    pub const fn new(sprite: Handle<PackedSprite>) -> Self {
        Self {
            sprite,
            aim_heading: 0.0,
            aim_elevation: STRAIGHT_DOWN,
            scale: 1.0,
            depth_m: Self::DEFAULT_DEPTH_M,
            opacity: 1.0,
            layers: DecalLayers::ALL,
            emission_nits: 0.0,
            fade_in_secs: 0.0,
            lifetime_secs: None,
            fade_out_secs: 0.0,
        }
    }

    /// The same decal, projected towards `aim_heading` and `aim_elevation`, in radians.
    #[must_use]
    pub const fn aimed(self, aim_heading: f32, aim_elevation: f32) -> Self {
        Self {
            aim_heading,
            aim_elevation,
            ..self
        }
    }

    /// The way the box projects the image: a unit vector of the world.
    #[must_use]
    pub fn aim(&self) -> Vec3 {
        heading_elevation_direction(self.aim_heading, self.aim_elevation)
    }

    /// Its box, its image's anchor at `position`, for its `image`.
    #[must_use]
    pub fn placed(&self, position: Vec3, image: DecalImage) -> DecalBox {
        let DecalImage { size_m, offset_m } = image;
        let aim = self.aim();
        let right = heading_right(self.aim_heading);
        // Laid flat, the image's top faces the heading; aimed level, it stands up.
        let up = right.cross(aim);
        let half_width = right * (0.5 * size_m.x * self.scale);
        let half_height = up * (0.5 * size_m.y * self.scale);
        DecalBox {
            center: position + (right * offset_m.x + up * offset_m.y) * self.scale,
            half_width,
            half_height,
            half_depth: aim * (0.5 * self.depth_m),
        }
    }

    /// How much of its opacity it shows at `age_secs` after it was placed, if the [`DecalLimit`] made it fade out
    /// from `forced_out_secs`: from 0 to 1, rising over its fade in, falling over its fade out.
    pub(crate) fn fade(&self, age_secs: f32, forced_out_secs: Option<f32>) -> f32 {
        let fade_in = ramp(age_secs, self.fade_in_secs);
        let Some(out_from) = self.fade_out_start(forced_out_secs) else {
            return fade_in;
        };
        fade_in * (1.0 - ramp(age_secs - out_from, self.fade_out_secs))
    }

    /// When it starts fading out, in seconds after it was placed: at the end of its life, or when the
    /// [`DecalLimit`] made it, whichever comes first; `None` if neither.
    fn fade_out_start(&self, forced_out_secs: Option<f32>) -> Option<f32> {
        match (self.lifetime_secs, forced_out_secs) {
            (Some(lifetime), Some(forced)) => Some(lifetime.min(forced)),
            (lifetime, forced) => lifetime.or(forced),
        }
    }

    /// Whether it has faded out whole at `age_secs`: its entity is removed.
    fn is_gone(&self, age_secs: f32, forced_out_secs: Option<f32>) -> bool {
        self.fade_out_start(forced_out_secs)
            .is_some_and(|start| age_secs >= start + self.fade_out_secs)
    }
}

/// From 0 to 1 over `duration` seconds from 0, `elapsed` seconds in; 1 at once if `duration` is 0.
fn ramp(elapsed: f32, duration: f32) -> f32 {
    if duration > 0.0 {
        (elapsed / duration).clamp(0.0, 1.0)
    } else if elapsed >= 0.0 {
        1.0
    } else {
        0.0
    }
}

/// How many decals with a lifetime may stay, a resource of the game: beyond, the oldest start fading out at once,
/// then are removed. Decals without a lifetime (placed in a scene) never count. 256 by default. The same at every
/// quality: a preset never changes what the scene holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecalLimit(pub u32);

impl DecalLimit {
    /// The default limit.
    pub const DEFAULT: Self = Self(256);
}

impl Default for DecalLimit {
    /// [`DEFAULT`](Self::DEFAULT).
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Resource for DecalLimit {}

/// How long a [`Decal`] has been placed, kept by the simulation (system `render.age_decals`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DecalAge {
    /// The tick it was first aged at: the order the [`DecalLimit`] removes decals in, and decals draw in, the oldest
    /// first.
    pub(crate) placed_tick: u64,
    /// Seconds since it was placed, at the current tick.
    pub(crate) age_secs: f32,
    /// Its age when the [`DecalLimit`] made it start fading out, if it did.
    pub(crate) forced_out_secs: Option<f32>,
}

impl Component for DecalAge {}

impl DecalAge {
    /// Whether the decal it ages counts in the [`DecalLimit`]: it has a lifetime and is not fading out yet.
    fn counts(&self, decal: &Decal) -> bool {
        decal.lifetime_secs.is_some()
            && decal
                .fade_out_start(self.forced_out_secs)
                .is_none_or(|start| self.age_secs < start)
    }
}

/// The decals counting in the [`DecalLimit`] at a tick, oldest first, kept from tick to tick so that aging them
/// allocates nothing once it fits the most decals there were: the order of each, as `(placed tick, entity index)`.
#[derive(Debug, Default)]
pub(crate) struct DecalOrder(Vec<(u64, u32)>);

impl Resource for DecalOrder {}

/// The simulation system `render.age_decals`: ages every [`Decal`] by the tick, starting those it sees for the first
/// time; removes those faded out whole; makes the oldest of those beyond the [`DecalLimit`] start fading out.
pub(crate) fn age_decals(
    time: Res<SimulationTime>,
    limit: Res<DecalLimit>,
    mut order: ResMut<DecalOrder>,
    mut aged: Query<(Entity, &Decal, &mut DecalAge)>,
    new: Query<Entity, (With<Decal>, Without<DecalAge>)>,
    mut commands: Commands,
) {
    for entity in new.iter() {
        commands.insert(
            entity,
            DecalAge {
                placed_tick: time.tick(),
                age_secs: 0.0,
                forced_out_secs: None,
            },
        );
    }
    order.0.clear();
    for (entity, decal, age) in aged.iter_mut() {
        age.age_secs += time.step_secs();
        if decal.is_gone(age.age_secs, age.forced_out_secs) {
            commands.despawn(entity);
        } else if age.counts(decal) {
            order.0.push((age.placed_tick, entity.index()));
        }
    }
    let excess = order.0.len().saturating_sub(limit.0 as usize);
    if excess == 0 {
        return;
    }
    order.0.sort_unstable();
    let last_removed = order.0[excess - 1];
    for (entity, decal, age) in aged.iter_mut() {
        let key = (age.placed_tick, entity.index());
        if age.counts(decal) && key.cmp(&last_removed) != Ordering::Greater {
            age.forced_out_secs = Some(age.age_secs);
        }
    }
}

#[cfg(test)]
mod tests {
    use fresnel_app::{App, Position};

    use super::*;
    use crate::camera::CameraAngle;
    use crate::test_support::{app, jobs};

    const TOLERANCE: f32 = 1e-5;
    /// Ticks in a second, the app's default rate.
    const TICKS_PER_SECOND: u64 = 60;

    fn decal() -> Decal {
        Decal::new(Handle::from_index(0))
    }

    fn image(size_m: Vec2, offset_m: Vec2) -> DecalImage {
        DecalImage { size_m, offset_m }
    }

    /// A decal lasting `lifetime_secs`, if given, then fading out over a second.
    fn lasting(lifetime_secs: Option<f32>) -> Decal {
        Decal {
            lifetime_secs,
            fade_out_secs: 1.0,
            ..decal()
        }
    }

    fn spawn(app: &mut App, decal: Decal) -> Entity {
        app.world_mut().spawn((Position::new(Vec3::ZERO), decal))
    }

    fn run_secs(app: &mut App, secs: u64) {
        app.run_ticks(secs * TICKS_PER_SECOND, &jobs())
            .expect("the app holds its resources");
    }

    fn is_alive(app: &App, entity: Entity) -> bool {
        app.world().get::<Decal>(entity).is_some()
    }

    #[test]
    fn a_decal_is_removed_once_its_life_and_its_fade_are_over() {
        let mut app = app(CameraAngle::DIMETRIC);
        let brief = spawn(&mut app, lasting(Some(1.0)));
        let kept = spawn(&mut app, lasting(None));
        run_secs(&mut app, 1);
        assert!(is_alive(&app, brief), "fading out");
        run_secs(&mut app, 1);
        assert!(!is_alive(&app, brief));
        assert!(is_alive(&app, kept));
    }

    #[test]
    fn beyond_the_limit_the_oldest_decals_fade_out_and_those_without_a_lifetime_stay() {
        let mut app = app(CameraAngle::DIMETRIC);
        app.world_mut().insert_resource(DecalLimit(2));
        let kept = spawn(&mut app, lasting(None));
        let oldest = spawn(&mut app, lasting(Some(60.0)));
        run_secs(&mut app, 1);
        let newer = [
            spawn(&mut app, lasting(Some(60.0))),
            spawn(&mut app, lasting(Some(60.0))),
        ];
        run_secs(&mut app, 2);
        assert!(!is_alive(&app, oldest), "faded out over its second");
        assert!(newer.iter().all(|&decal| is_alive(&app, decal)));
        assert!(is_alive(&app, kept), "never counted");
    }

    #[test]
    fn a_flat_decal_lies_on_the_ground_its_top_towards_its_heading() {
        let placed = decal().placed(
            Vec3::new(1.0, 2.0, 0.0),
            image(Vec2::new(2.0, 1.0), Vec2::ZERO),
        );
        assert!(placed.half_width.abs_diff_eq(Vec3::X, TOLERANCE));
        assert!(placed.half_height.abs_diff_eq(Vec3::Y * 0.5, TOLERANCE));
        assert!(placed.half_depth.abs_diff_eq(Vec3::NEG_Z * 0.5, TOLERANCE));
        assert!(
            placed
                .center
                .abs_diff_eq(Vec3::new(1.0, 2.0, 0.0), TOLERANCE)
        );
    }

    #[test]
    fn a_level_decal_stands_up_facing_its_heading() {
        let turned = decal().aimed(std::f32::consts::FRAC_PI_2, 0.0);
        let placed = turned.placed(Vec3::ZERO, image(Vec2::ONE, Vec2::ZERO));
        // Aimed towards +X: its width runs towards -Y, its height up.
        assert!(placed.half_width.abs_diff_eq(Vec3::NEG_Y * 0.5, TOLERANCE));
        assert!(placed.half_height.abs_diff_eq(Vec3::Z * 0.5, TOLERANCE));
        assert!(placed.half_depth.abs_diff_eq(Vec3::X * 0.5, TOLERANCE));
    }

    #[test]
    fn the_box_is_centered_on_the_images_center_scaled() {
        let scaled = Decal {
            scale: 2.0,
            ..decal()
        };
        let placed = scaled.placed(Vec3::ZERO, image(Vec2::ONE, Vec2::new(0.25, -0.5)));
        assert!(
            placed
                .center
                .abs_diff_eq(Vec3::new(0.5, -1.0, 0.0), TOLERANCE)
        );
        assert!(placed.half_width.abs_diff_eq(Vec3::X, TOLERANCE));
    }

    #[test]
    fn a_decal_fades_in_then_out_at_the_end_of_its_life() {
        let fading = Decal {
            fade_in_secs: 1.0,
            lifetime_secs: Some(10.0),
            fade_out_secs: 2.0,
            ..decal()
        };
        assert!((fading.fade(0.5, None) - 0.5).abs() < TOLERANCE);
        assert!((fading.fade(5.0, None) - 1.0).abs() < TOLERANCE);
        assert!((fading.fade(11.0, None) - 0.5).abs() < TOLERANCE);
        assert!(!fading.is_gone(11.9, None));
        assert!(fading.is_gone(12.0, None));
    }

    #[test]
    fn a_decal_without_a_lifetime_stays_unless_forced_out() {
        let lasting = Decal {
            fade_out_secs: 1.0,
            ..decal()
        };
        assert!((lasting.fade(1_000.0, None) - 1.0).abs() < TOLERANCE);
        assert!(!lasting.is_gone(1_000.0, None));
        assert!((lasting.fade(3.5, Some(3.0)) - 0.5).abs() < TOLERANCE);
        assert!(lasting.is_gone(4.0, Some(3.0)));
    }

    #[test]
    fn without_fades_a_decal_shows_whole_and_goes_at_once() {
        let sudden = Decal {
            lifetime_secs: Some(2.0),
            ..decal()
        };
        assert!((sudden.fade(0.0, None) - 1.0).abs() < TOLERANCE);
        assert!(sudden.is_gone(2.0, None));
    }
}
