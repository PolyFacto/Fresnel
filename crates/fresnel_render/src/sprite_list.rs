//! The frame's sprites, ready for the GPU: interpolated, grouped by material, and cut into batches that share
//! one.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use fresnel_app::{FrameTime, Position, SimulationTime, Turn};
use fresnel_core::math::{Vec2, Vec3};
use fresnel_core::profile_scope;
use fresnel_ecs::{Entity, Query, Res, ResMut, Resource};
use fresnel_jobs::JobSystem;

use crate::animated_sprite::AnimatedSprite;
use crate::color::Color;
use crate::drawn_sprite::{DrawnSprite, SpriteMaterial};
use crate::shows_through::{NOT_SHOWN_THROUGH, ShowsThrough};
use crate::sprite::Sprite;
use crate::sprite_sheet::SpriteSheets;

/// Sprites per batch of the parallel loops: a few microseconds of work each.
pub(crate) const BATCH_LEN: usize = 1_024;
/// Sprites per batch of the parallel sort: sorting one takes some tens of microseconds.
const SORT_BATCH_LEN: usize = 4_096;

/// A sprite as the sprite shader reads it (`shaders/sprites.wgsl`): one instance of the quad.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct SpriteInstance {
    /// Where the anchor stands in the world this frame, in meters.
    pub(crate) position: Vec3,
    pub(crate) tint: GpuTint,
    /// In the world, meters.
    pub(crate) size: Vec2,
    /// Fractions of the size, from the bottom-left corner.
    pub(crate) anchor: Vec2,
    /// Top-left corner of the texture's region, fractions of the texture.
    pub(crate) region_min: Vec2,
    /// Bottom-right corner of the texture's region, fractions of the texture.
    pub(crate) region_max: Vec2,
    /// Meters along the view from the anchor's depth that the depth layer's 0 and 1 stand for.
    pub(crate) depth_range_m: Vec2,
    /// Luminance of the emission layer's white, candelas per square meter.
    pub(crate) emission_nits: f32,
    /// How far the anchor moved since the previous frame, in meters: where the temporal anti-aliasing finds what
    /// the sprite's pixels showed then.
    pub(crate) motion: Vec3,
}

/// A sprite's tint as the GPU reads it: red, green and blue from 0 to 1 in 65,535 steps, linear, and a fourth
/// value unused: 8 bytes instead of 12.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
pub(crate) struct GpuTint([u16; 4]);

impl From<Color> for GpuTint {
    /// `color`, each component clamped to 0 to 1, to the nearest step.
    fn from(color: Color) -> Self {
        // A half step, then the cast's truncation: rounding without `f32::round`, a library call on x86-64's
        // baseline. The cast saturates, clamping too.
        let step = |component: f32| (component * f32::from(u16::MAX) + 0.5) as u16;
        Self([
            step(color.red),
            step(color.green),
            step(color.blue),
            u16::MAX,
        ])
    }
}

/// Consecutive sprites of the frame's list drawn with one material: one draw call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SpriteBatch {
    pub(crate) material: SpriteMaterial,
    /// Indices of the sprites in [`SpriteList::instances`].
    pub(crate) instances: Range<u32>,
}

/// A sprite as gathered from the world, in the order of the query.
#[derive(Clone, Copy, Debug, Default)]
struct GatheredSprite {
    /// Where it comes in the draw order, its row not set yet.
    order: DrawOrder,
    instance: SpriteInstance,
    /// The color it shows through what hides it in, as the GPU reads it ([`ShowsThrough::gpu_color`]), or
    /// [`NOT_SHOWN_THROUGH`].
    shown_through: u32,
}

/// Where a sprite comes in the frame, as one integer that sorts in draw order. From the most significant
/// bits: its material's kind and index ([`SpriteMaterial::key`]), so that sprites sharing a material share a
/// batch; the entity's index, so that the order of sprites standing at the same depth, which decides the one
/// shown, stays the same from frame to frame; the row the sprite was gathered at in [`SpriteList::gathered`].
/// Every key differs, as entities do.
///
/// The depth buffer decides which sprite shows at each pixel: sprites need no order along the view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct DrawOrder(u128);

impl DrawOrder {
    /// Bits of each of the four fields.
    const FIELD_BITS: u32 = u32::BITS;

    /// The order of a sprite drawn with `material`, of the entity of index `entity`; its row is set later.
    fn new(material: SpriteMaterial, entity: u32) -> Self {
        let (kind, index) = material.key();
        let fields = [kind, index, entity];
        Self(fields.into_iter().fold(0, |key, field| {
            (key | u128::from(field)) << Self::FIELD_BITS
        }))
    }

    /// The order with its row set to `row`.
    fn with_row(self, row: u32) -> Self {
        Self(self.0 | u128::from(row))
    }

    /// The field at `position`, counted from the least significant.
    fn field(self, position: u32) -> u32 {
        (self.0 >> (position * Self::FIELD_BITS)) as u32
    }

    /// The material.
    fn material(self) -> SpriteMaterial {
        SpriteMaterial::from_key((self.field(3), self.field(2)))
    }

    /// The index of the sprite's entity.
    fn entity(self) -> u32 {
        self.field(1)
    }

    /// The row the sprite was gathered at.
    fn row(self) -> usize {
        self.field(0) as usize
    }
}

/// The frame's sprites, ready for the GPU, a resource the presentation fills (system `render.sprites`) and the
/// renderer draws. Its buffers are kept from frame to frame: once they fit the busiest frame, preparing
/// allocates nothing.
#[derive(Debug, Default)]
pub(crate) struct SpriteList {
    gathered: Vec<GatheredSprite>,
    /// The animated sprites, gathered apart: those showing nothing are left out of
    /// [`gathered`](Self::gathered).
    gathered_animated: Vec<Option<GatheredSprite>>,
    order: Vec<DrawOrder>,
    /// Holds [`order`](Self::order) between the passes of the parallel sort.
    sort_scratch: Vec<DrawOrder>,
    instances: Vec<SpriteInstance>,
    /// The color each of [`instances`](Self::instances) shows through what hides it in, in their order; empty when
    /// none does.
    shown_through: Vec<u32>,
    batches: Vec<SpriteBatch>,
    /// When the previous frame was drawn, in ticks of the simulation; `None` before the first.
    previous_frame_ticks: Option<f64>,
}

impl Resource for SpriteList {}

impl SpriteList {
    /// The frame's sprites, grouped by material.
    pub(crate) fn instances(&self) -> &[SpriteInstance] {
        &self.instances
    }

    /// The index of the entity of each of the frame's sprites ([`Entity::index`]), in the order of
    /// [`instances`](Self::instances).
    pub(crate) fn entity_indices(&self) -> impl ExactSizeIterator<Item = u32> + '_ {
        self.order.iter().map(|order| order.entity())
    }

    /// The color each of the frame's sprites shows through what hides it in ([`ShowsThrough::gpu_color`], or
    /// [`NOT_SHOWN_THROUGH`]), in the order of [`instances`](Self::instances); `None` when none shows through.
    pub(crate) fn shown_through(&self) -> Option<&[u32]> {
        (!self.shown_through.is_empty()).then_some(&self.shown_through)
    }

    /// The frame's draw calls, in order: runs of [`instances`](Self::instances) sharing a material, plain
    /// sprites first.
    pub(crate) fn batches(&self) -> &[SpriteBatch] {
        &self.batches
    }

    /// Sets the list to the sprites of `still` and `animated`, cut from `sheets`, as the frame drawn at `time`
    /// shows them, with the colors they show through what hides them in if some entities show through
    /// (`is_shown_through`); in parallel on `jobs`.
    fn prepare(
        &mut self,
        (still, animated, is_shown_through): (
            &Query<'_, StillSprite<'_>>,
            &Query<'_, MovingSprite<'_>>,
            bool,
        ),
        sheets: &SpriteSheets,
        time: FrameTicks,
        jobs: &JobSystem,
    ) {
        let now = time.ticks();
        let time = GatherTime {
            interpolation: time.interpolation,
            ticks_since_previous_frame: self
                .previous_frame_ticks
                .map_or(0.0, |previous| (now - previous) as f32),
        };
        self.previous_frame_ticks = Some(now);
        still.par_map_into(
            jobs,
            BATCH_LEN,
            &mut self.gathered,
            |(entity, sprite, position, shows_through)| {
                gather(
                    (entity, &DrawnSprite::from(sprite), shows_through),
                    position,
                    time,
                )
            },
        );
        animated.par_map_into(
            jobs,
            BATCH_LEN,
            &mut self.gathered_animated,
            |(entity, animated, position, turn, shows_through)| {
                let sprite = sheets.sprite_of(animated, turn)?;
                Some(gather((entity, &sprite, shows_through), position, time))
            },
        );
        self.gathered
            .extend(self.gathered_animated.iter().flatten().copied());
        self.sort(jobs);
        self.fill_instances(jobs);
        self.shown_through.clear();
        if is_shown_through {
            self.fill_shown_through(jobs);
        }
        self.cut_batches();
    }

    /// Sorts the gathered sprites into [`DrawOrder`], in parallel on `jobs`.
    fn sort(&mut self, jobs: &JobSystem) {
        profile_scope!("render.sprites.sort");
        self.order.clear();
        self.order.extend(
            self.gathered
                .iter()
                .zip(0..)
                .map(|(sprite, row)| sprite.order.with_row(row)),
        );
        // Every key differs: the unstable sort gives the one order there is.
        jobs.parallel_sort(&mut self.order, SORT_BATCH_LEN, &mut self.sort_scratch);
    }

    /// Copies the gathered sprites into [`instances`](Self::instances), in draw order, in parallel on `jobs`.
    fn fill_instances(&mut self, jobs: &JobSystem) {
        profile_scope!("render.sprites.fill");
        let (gathered, order) = (&self.gathered, &self.order);
        self.instances.resize(order.len(), SpriteInstance::zeroed());
        jobs.parallel_for_mut(&mut self.instances, BATCH_LEN, |first, instances| {
            for (instance, order) in instances.iter_mut().zip(&order[first..]) {
                *instance = gathered[order.row()].instance;
            }
        });
    }

    /// Copies the colors the gathered sprites show through what hides them in into
    /// [`shown_through`](Self::shown_through), emptied, in draw order, in parallel on `jobs`.
    fn fill_shown_through(&mut self, jobs: &JobSystem) {
        profile_scope!("render.sprites.shown_through");
        let (gathered, order) = (&self.gathered, &self.order);
        self.shown_through.resize(order.len(), NOT_SHOWN_THROUGH);
        jobs.parallel_for_mut(&mut self.shown_through, BATCH_LEN, |first, colors| {
            for (color, order) in colors.iter_mut().zip(&order[first..]) {
                *color = gathered[order.row()].shown_through;
            }
        });
    }

    /// Cuts the sorted sprites into runs that share a material.
    fn cut_batches(&mut self) {
        self.batches.clear();
        for (order, index) in self.order.iter().zip(0..) {
            let material = order.material();
            match self.batches.last_mut() {
                Some(batch) if batch.material == material => batch.instances.end = index + 1,
                _ => self.batches.push(SpriteBatch {
                    material,
                    instances: index..index + 1,
                }),
            }
        }
    }
}

/// When a frame is drawn: the last tick simulated, and how far the frame stands from it towards the next.
#[derive(Clone, Copy, Debug)]
struct FrameTicks {
    tick: u64,
    /// From 0 to 1.
    interpolation: f32,
}

impl FrameTicks {
    /// The time of the frame, in ticks since the first.
    fn ticks(self) -> f64 {
        // A `u64` of ticks as an `f64` stays exact for 285,000 years at 1,000 ticks a second.
        self.tick as f64 + f64::from(self.interpolation)
    }
}

/// What gathering a sprite needs of the frame's time.
#[derive(Clone, Copy, Debug)]
struct GatherTime {
    /// How far the frame stands from the previous tick towards the current one, from 0 to 1.
    interpolation: f32,
    /// Ticks since the previous frame: how much of its motion over a tick a sprite made since then.
    ticks_since_previous_frame: f32,
}

/// A sprite of the world as [`prepare_sprites`] queries it: its entity, the sprite, where it stands, and whether
/// it shows through what hides it.
type StillSprite<'a> = (Entity, &'a Sprite, &'a Position, Option<&'a ShowsThrough>);
/// An animated sprite of the world as [`prepare_sprites`] queries it, as [`StillSprite`], with the quarter turns
/// of its model.
type MovingSprite<'a> = (
    Entity,
    &'a AnimatedSprite,
    &'a Position,
    Option<&'a Turn>,
    Option<&'a ShowsThrough>,
);

/// `sprite`, of `entity`, showing through what hides it if `shows_through` says so, at `position`, as the frame
/// drawn at `time` shows it.
///
/// Its motion since the previous frame assumes it moved over the previous tick as over the current one: exact for
/// steady motion, which is what a frame shows between two ticks.
fn gather(
    (entity, sprite, shows_through): (Entity, &DrawnSprite, Option<&ShowsThrough>),
    position: &Position,
    time: GatherTime,
) -> GatheredSprite {
    let tick_motion = position.current - position.previous();
    GatheredSprite {
        order: DrawOrder::new(sprite.material, entity.index()),
        instance: SpriteInstance {
            position: position.interpolated(time.interpolation),
            tint: sprite.tint.into(),
            size: sprite.size,
            anchor: sprite.anchor,
            region_min: sprite.region.min,
            region_max: sprite.region.max,
            depth_range_m: sprite.depth_range_m,
            emission_nits: sprite.emission_nits,
            motion: tick_motion * time.ticks_since_previous_frame,
        },
        shown_through: shows_through.map_or(NOT_SHOWN_THROUGH, |shows| shows.gpu_color()),
    }
}

/// The presentation system `render.sprites`: fills the [`SpriteList`] with the world's sprites and animated
/// sprites as the frame shows them, and the colors they show through what hides them in when an entity shows through.
#[expect(
    clippy::too_many_arguments,
    reason = "one argument per system parameter, as the schedule passes them"
)]
pub(crate) fn prepare_sprites(
    still: Query<StillSprite<'_>>,
    animated: Query<MovingSprite<'_>>,
    shows_through: Query<&ShowsThrough>,
    sheets: Res<SpriteSheets>,
    simulation: Res<SimulationTime>,
    time: Res<FrameTime>,
    mut list: ResMut<SpriteList>,
    jobs: &JobSystem,
) {
    let time = FrameTicks {
        tick: simulation.tick(),
        interpolation: time.interpolation(),
    };
    let is_shown_through = shows_through.iter().next().is_some();
    list.prepare((&still, &animated, is_shown_through), &sheets, time, jobs);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fresnel_app::App;
    use fresnel_assets::Handle;

    use super::*;
    use crate::camera::CameraAngle;
    use crate::presentation::add_render_systems;
    use crate::sprite::TextureRegion;
    use crate::sprite_sheet::SpritePage;
    use crate::test_support::{HALF_TICK, app, frame, jobs};
    use crate::texture::Texture;

    /// Sprites of the large tests: several batches of the parallel loops.
    const MANY_SPRITES: u32 = 5_000;

    const STONE: Handle<Texture> = Handle::from_index(0);
    const GRASS: Handle<Texture> = Handle::from_index(1);

    fn spawn(app: &mut App, at: Vec3, texture: Handle<Texture>) -> Entity {
        app.world_mut()
            .spawn((Position::new(at), Sprite::new(texture, Vec2::ONE)))
    }

    /// Runs a frame of `app` drawn halfway between two ticks; returns the sprite list it prepared.
    fn prepare<'a>(app: &'a mut App, jobs: &JobSystem) -> &'a SpriteList {
        frame(app, HALF_TICK, jobs)
    }

    fn positions(list: &SpriteList) -> Vec<Vec3> {
        list.instances()
            .iter()
            .map(|instance| instance.position)
            .collect()
    }

    fn batches(list: &SpriteList) -> Vec<(SpriteMaterial, Range<u32>)> {
        list.batches()
            .iter()
            .map(|batch| (batch.material, batch.instances.clone()))
            .collect()
    }

    #[test]
    fn tints_reach_the_gpu_in_sixteen_bits_from_zero_to_one() {
        assert_eq!(GpuTint::from(Color::WHITE), GpuTint([u16::MAX; 4]));
        assert_eq!(
            GpuTint::from(Color::new(-1.0, 0.5, 2.0)),
            GpuTint([0, 32_768, u16::MAX, u16::MAX])
        );
    }

    #[test]
    fn draw_orders_keep_their_fields() {
        let packed = SpriteMaterial::Packed(SpritePage::from_index(3));
        let order = DrawOrder::new(packed, 11).with_row(5);
        assert_eq!(
            (order.material(), order.entity(), order.row()),
            (packed, 11, 5)
        );
        let plain = SpriteMaterial::Plain(GRASS);
        assert!(DrawOrder::new(plain, 11) < DrawOrder::new(plain, 12));
        assert!(DrawOrder::new(plain, 12) < DrawOrder::new(packed, 0));
    }

    #[test]
    fn sprites_showing_through_give_their_color_in_draw_order() {
        let (mut app, jobs) = (app(CameraAngle::DIMETRIC), jobs());
        spawn(&mut app, Vec3::ZERO, GRASS);
        assert_eq!(
            prepare(&mut app, &jobs).shown_through(),
            None,
            "nothing shows through"
        );
        // Drawn first, as its texture's index comes first.
        let ball = spawn(&mut app, Vec3::X, STONE);
        let shows = ShowsThrough::new(Color::new(1.0, 0.0, 0.0));
        app.world_mut().insert(ball, shows).expect("alive");
        assert_eq!(
            prepare(&mut app, &jobs).shown_through(),
            Some(&[shows.gpu_color(), NOT_SHOWN_THROUGH][..])
        );
    }

    #[test]
    fn sprites_sharing_a_texture_share_a_draw_call_whatever_their_depth() {
        let (mut app, jobs) = (app(CameraAngle::DIMETRIC), jobs());
        // From the farthest: stone, stone, grass, stone.
        for (step, texture) in [(3.0, STONE), (2.0, STONE), (1.0, GRASS), (0.0, STONE)] {
            spawn(&mut app, Vec3::new(step, step, 0.0), texture);
        }
        assert_eq!(
            batches(prepare(&mut app, &jobs)),
            [
                (SpriteMaterial::Plain(STONE), 0..3),
                (SpriteMaterial::Plain(GRASS), 3..4)
            ]
        );
    }

    #[test]
    fn many_sprites_make_a_draw_call_per_texture() {
        let (mut app, jobs) = (app(CameraAngle::ISOMETRIC), jobs());
        for index in 0..MANY_SPRITES {
            // Scattered depths, in no order.
            let scattered = (index * 7_919 % MANY_SPRITES) as f32;
            let texture = if index % 2 == 0 { STONE } else { GRASS };
            spawn(
                &mut app,
                Vec3::new(scattered, -scattered / 2.0, 0.0),
                texture,
            );
        }
        let half = MANY_SPRITES / 2;
        assert_eq!(
            batches(prepare(&mut app, &jobs)),
            [
                (SpriteMaterial::Plain(STONE), 0..half),
                (SpriteMaterial::Plain(GRASS), half..MANY_SPRITES)
            ]
        );
    }

    #[test]
    fn the_order_of_sprites_sharing_a_texture_survives_changes_to_the_world() {
        let (mut app, jobs) = (app(CameraAngle::TOP_DOWN), jobs());
        let entities: Vec<Entity> = (0..MANY_SPRITES)
            .map(|index| spawn(&mut app, Vec3::new(index as f32, 0.0, 0.0), STONE))
            .collect();
        let before = positions(prepare(&mut app, &jobs));
        // Despawning moves the last rows of the table into the holes: the query's order changes.
        for entity in entities.iter().step_by(7) {
            app.world_mut().despawn(*entity).expect("alive");
        }
        let after = positions(prepare(&mut app, &jobs));
        let kept: Vec<Vec3> = before
            .iter()
            .enumerate()
            .filter(|(index, _)| index % 7 != 0)
            .map(|(_, position)| *position)
            .collect();
        assert_eq!(after, kept);
    }

    #[test]
    fn sprites_are_drawn_between_the_previous_tick_and_the_current_one() {
        let (mut app, jobs) = (app(CameraAngle::DIMETRIC), jobs());
        let mover = spawn(&mut app, Vec3::ZERO, STONE);
        app.world_mut()
            .get_mut::<Position>(mover)
            .expect("alive")
            .current = Vec3::new(2.0, 4.0, 0.0);
        assert_eq!(
            positions(prepare(&mut app, &jobs)),
            [Vec3::new(1.0, 2.0, 0.0)]
        );
    }

    #[test]
    fn a_sprite_carries_its_looks_to_the_gpu() {
        let (mut app, jobs) = (app(CameraAngle::DIMETRIC), jobs());
        let sprite = Sprite {
            region: TextureRegion {
                min: Vec2::new(0.25, 0.0),
                max: Vec2::new(0.5, 1.0),
            },
            anchor: Vec2::splat(0.5),
            tint: Color::new(1.0, 0.5, 0.0),
            emission_nits: 3.0,
            ..Sprite::new(GRASS, Vec2::new(0.5, 2.0))
        };
        app.world_mut().spawn((Position::new(Vec3::X), sprite));
        let list = prepare(&mut app, &jobs);
        assert_eq!(
            list.instances(),
            [SpriteInstance {
                position: Vec3::X,
                tint: sprite.tint.into(),
                size: sprite.size,
                anchor: sprite.anchor,
                region_min: sprite.region.min,
                region_max: sprite.region.max,
                depth_range_m: Vec2::ZERO,
                emission_nits: sprite.emission_nits,
                motion: Vec3::ZERO,
            }]
        );
        assert_eq!(batches(list), [(SpriteMaterial::Plain(GRASS), 0..1)]);
    }

    #[test]
    fn a_sprite_carries_its_motion_since_the_previous_frame() {
        let (mut app, jobs) = (app(CameraAngle::DIMETRIC), jobs());
        let entity = spawn(&mut app, Vec3::ZERO, STONE);
        assert_eq!(
            frame(&mut app, Duration::ZERO, &jobs).instances()[0].motion,
            Vec3::ZERO,
            "the first frame has no previous one"
        );
        // Moving 2 meters a tick, drawn half a tick later: a meter further.
        app.world_mut()
            .get_mut::<Position>(entity)
            .expect("spawned with a position")
            .current = Vec3::new(2.0, 0.0, 0.0);
        let list = prepare(&mut app, &jobs);
        assert_eq!(list.instances()[0].motion, Vec3::new(1.0, 0.0, 0.0));
    }

    #[test]
    fn each_sprite_names_its_entity_in_draw_order() {
        let (mut app, jobs) = (app(CameraAngle::DIMETRIC), jobs());
        let grass = spawn(&mut app, Vec3::ZERO, GRASS);
        let stone = spawn(&mut app, Vec3::X, STONE);
        let list = prepare(&mut app, &jobs);
        assert_eq!(
            list.entity_indices().collect::<Vec<_>>(),
            [stone.index(), grass.index()]
        );
    }

    #[test]
    fn sprites_without_a_position_are_not_drawn() {
        let (mut app, jobs) = (app(CameraAngle::DIMETRIC), jobs());
        app.world_mut().spawn((Sprite::new(STONE, Vec2::ONE),));
        let list = prepare(&mut app, &jobs);
        assert!(list.instances().is_empty() && list.batches().is_empty());
    }

    #[test]
    fn adding_the_systems_twice_adds_them_once() {
        let (mut app, jobs) = (app(CameraAngle::DIMETRIC), jobs());
        add_render_systems(&mut app);
        spawn(&mut app, Vec3::ZERO, STONE);
        assert_eq!(prepare(&mut app, &jobs).instances().len(), 1);
    }
}
