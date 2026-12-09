//! The frame's sprites, ready for the GPU: interpolated, sorted from the farthest to the nearest, and cut into
//! batches that share a texture.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use fresnel_app::{FrameTime, Position};
use fresnel_assets::Handle;
use fresnel_core::math::{Vec2, Vec3};
use fresnel_core::profile_scope;
use fresnel_ecs::{Entity, Query, Res, ResMut, Resource};
use fresnel_jobs::JobSystem;

use crate::animated_sprite::AnimatedSprite;
use crate::camera::Camera;
use crate::color::Color;
use crate::sprite::Sprite;
use crate::sprite_sheet::SpriteSheets;
use crate::texture::Texture;

/// Sprites per batch of the parallel loops: a few microseconds of work each.
pub(crate) const BATCH_LEN: usize = 1_024;
/// Sprites per batch of the parallel sort: sorting one takes some tens of microseconds.
const SORT_BATCH_LEN: usize = 4_096;

/// The sign bit of an `f32`.
const SIGN_BIT: u32 = 1 << 31;

/// A sprite as the sprite shader reads it (`shaders/sprites.wgsl`): one instance of the quad.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct SpriteInstance {
    /// Where the anchor stands in the world this frame, in meters.
    pub(crate) position: Vec3,
    pub(crate) tint: Color,
    /// In the world, meters.
    pub(crate) size: Vec2,
    /// Fractions of the size, from the bottom-left corner.
    pub(crate) anchor: Vec2,
    /// Top-left corner of the texture's region, fractions of the texture.
    pub(crate) region_min: Vec2,
    /// Bottom-right corner of the texture's region, fractions of the texture.
    pub(crate) region_max: Vec2,
}

/// Consecutive sprites of the frame's list drawn with one texture: one draw call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SpriteBatch {
    pub(crate) texture: Handle<Texture>,
    /// Indices of the sprites in [`SpriteList::instances`].
    pub(crate) instances: Range<u32>,
}

/// A sprite as gathered from the world, in the order of the query.
#[derive(Clone, Copy, Debug, Default)]
struct GatheredSprite {
    /// Where it comes in the draw order, its row not set yet.
    order: DrawOrder,
    instance: SpriteInstance,
}

/// Where a sprite comes in the frame, as one integer that sorts in draw order. From the most significant
/// bits: the depth along the view, the farthest first ([`far_first`]); the texture, so that sprites at equal
/// depth share batches; the entity's index, so that the order of equals stays the same from frame to frame;
/// the row the sprite was gathered at in [`SpriteList::gathered`]. Every key differs, as entities do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct DrawOrder(u128);

impl DrawOrder {
    /// Bits of each of the four fields.
    const FIELD_BITS: u32 = u32::BITS;

    /// The order of a sprite at `depth` (from [`far_first`]) with the texture of index `texture`, of the entity
    /// of index `entity`; its row is set later.
    fn new(depth: u32, texture: u32, entity: u32) -> Self {
        let fields = [depth, texture, entity];
        Self(fields.into_iter().fold(0, |key, field| {
            (key | u128::from(field)) << Self::FIELD_BITS
        }))
    }

    /// The order with its row set to `row`.
    fn with_row(self, row: u32) -> Self {
        Self(self.0 | u128::from(row))
    }

    /// The texture's index.
    fn texture(self) -> u32 {
        (self.0 >> (2 * Self::FIELD_BITS)) as u32
    }

    /// The row the sprite was gathered at.
    fn row(self) -> usize {
        (self.0 as u32) as usize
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
    batches: Vec<SpriteBatch>,
}

impl Resource for SpriteList {}

impl SpriteList {
    /// The frame's sprites, from the farthest to the nearest.
    pub(crate) fn instances(&self) -> &[SpriteInstance] {
        &self.instances
    }

    /// The frame's draw calls, in order: runs of [`instances`](Self::instances) sharing a texture.
    pub(crate) fn batches(&self) -> &[SpriteBatch] {
        &self.batches
    }

    /// Sets the list to the sprites of `still` and `animated`, cut from `sheets`, seen through `view`; in
    /// parallel on `jobs`.
    fn prepare(
        &mut self,
        still: &Query<'_, (Entity, &Sprite, &Position)>,
        animated: &Query<'_, (Entity, &AnimatedSprite, &Position)>,
        sheets: &SpriteSheets,
        view: &FrameView,
        jobs: &JobSystem,
    ) {
        still.par_map_into(
            jobs,
            BATCH_LEN,
            &mut self.gathered,
            |(entity, sprite, position)| view.gather(entity, sprite, position),
        );
        animated.par_map_into(
            jobs,
            BATCH_LEN,
            &mut self.gathered_animated,
            |(entity, animated, position)| {
                let sprite = sheets.sprite_of(animated)?;
                Some(view.gather(entity, &sprite, position))
            },
        );
        self.gathered
            .extend(self.gathered_animated.iter().flatten().copied());
        self.sort(jobs);
        self.fill_instances(jobs);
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

    /// Cuts the sorted sprites into runs that share a texture.
    fn cut_batches(&mut self) {
        self.batches.clear();
        for (order, index) in self.order.iter().zip(0..) {
            let texture = Handle::from_index(order.texture());
            match self.batches.last_mut() {
                Some(batch) if batch.texture == texture => batch.instances.end = index + 1,
                _ => self.batches.push(SpriteBatch {
                    texture,
                    instances: index..index + 1,
                }),
            }
        }
    }
}

/// How the frame sees the world: along `forward`, at `interpolation` of the way from the previous tick to the
/// current one.
struct FrameView {
    forward: Vec3,
    interpolation: f32,
}

impl FrameView {
    /// `sprite`, of `entity`, at `position`, as the frame draws it.
    fn gather(&self, entity: Entity, sprite: &Sprite, position: &Position) -> GatheredSprite {
        let anchor = position.interpolated(self.interpolation);
        GatheredSprite {
            order: DrawOrder::new(
                far_first(anchor.dot(self.forward)),
                sprite.texture.index(),
                entity.index(),
            ),
            instance: SpriteInstance {
                position: anchor,
                tint: sprite.tint,
                size: sprite.size,
                anchor: sprite.anchor,
                region_min: sprite.region.min,
                region_max: sprite.region.max,
            },
        }
    }
}

/// `depth` along the view (meters, larger is farther) as a key that sorts the farthest first.
fn far_first(depth: f32) -> u32 {
    let bits = depth.to_bits();
    // As unsigned integers, floats sort like their values once negatives have every bit flipped and positives
    // their sign bit set.
    let nearest_first = if bits & SIGN_BIT == 0 {
        bits | SIGN_BIT
    } else {
        !bits
    };
    !nearest_first
}

/// The presentation system `render.sprites`: fills the [`SpriteList`] with the world's sprites and animated
/// sprites as the frame shows them.
pub(crate) fn prepare_sprites(
    still: Query<(Entity, &Sprite, &Position)>,
    animated: Query<(Entity, &AnimatedSprite, &Position)>,
    sheets: Res<SpriteSheets>,
    camera: Res<Camera>,
    time: Res<FrameTime>,
    mut list: ResMut<SpriteList>,
    jobs: &JobSystem,
) {
    let view = FrameView {
        forward: camera.angle.axes().forward,
        interpolation: time.interpolation(),
    };
    list.prepare(&still, &animated, &sheets, &view, jobs);
}

#[cfg(test)]
mod tests {
    use fresnel_app::App;

    use super::*;
    use crate::camera::CameraAngle;
    use crate::presentation::add_render_systems;
    use crate::sprite::TextureRegion;
    use crate::test_support::{HALF_TICK, app, frame, jobs};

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

    fn batches(list: &SpriteList) -> Vec<(Handle<Texture>, Range<u32>)> {
        list.batches()
            .iter()
            .map(|batch| (batch.texture, batch.instances.clone()))
            .collect()
    }

    #[test]
    fn draw_orders_keep_their_fields() {
        let order = DrawOrder::new(7, 3, 11).with_row(5);
        assert_eq!((order.texture(), order.row()), (3, 5));
        assert!(DrawOrder::new(7, 3, 11) < DrawOrder::new(7, 3, 12));
        assert!(DrawOrder::new(7, 3, 12) < DrawOrder::new(7, 4, 0));
        assert!(DrawOrder::new(7, 4, 0) < DrawOrder::new(8, 0, 0));
    }

    #[test]
    fn farther_depths_come_first() {
        let depths = [-1e9, -3.5, -1.0, -0.0, 0.0, 1e-6, 2.0, 7.25, 1e9];
        for pair in depths.windows(2) {
            assert!(far_first(pair[1]) < far_first(pair[0]), "{pair:?}");
        }
    }

    #[test]
    fn sprites_are_drawn_from_the_farthest_to_the_nearest() {
        // Seen from the south-west (yaw 45°): +X+Y is farther, and so is lower (the camera looks down).
        let (mut app, jobs) = (app(CameraAngle::DIMETRIC), jobs());
        let near = Vec3::new(-2.0, -2.0, 0.0);
        let far = Vec3::new(3.0, 3.0, 0.0);
        let middle = Vec3::ZERO;
        let flying = Vec3::new(0.0, 0.0, 2.0);
        for at in [near, far, flying, middle] {
            spawn(&mut app, at, STONE);
        }
        assert_eq!(
            positions(prepare(&mut app, &jobs)),
            [far, middle, flying, near]
        );
    }

    #[test]
    fn sprites_sharing_a_texture_in_a_row_share_a_draw_call() {
        let (mut app, jobs) = (app(CameraAngle::DIMETRIC), jobs());
        // From the farthest: stone, stone, grass, stone.
        for (step, texture) in [(3.0, STONE), (2.0, STONE), (1.0, GRASS), (0.0, STONE)] {
            spawn(&mut app, Vec3::new(step, step, 0.0), texture);
        }
        assert_eq!(
            batches(prepare(&mut app, &jobs)),
            [(STONE, 0..2), (GRASS, 2..3), (STONE, 3..4)]
        );
    }

    #[test]
    fn equal_depths_are_grouped_by_texture() {
        // Seen from above, everything on the ground is at the same depth.
        let (mut app, jobs) = (app(CameraAngle::TOP_DOWN), jobs());
        for index in 0..MANY_SPRITES {
            let texture = if index % 2 == 0 { STONE } else { GRASS };
            spawn(&mut app, Vec3::new(index as f32, 0.0, 0.0), texture);
        }
        let half = MANY_SPRITES / 2;
        assert_eq!(
            batches(prepare(&mut app, &jobs)),
            [(STONE, 0..half), (GRASS, half..MANY_SPRITES)]
        );
    }

    #[test]
    fn the_order_of_equals_survives_changes_to_the_world() {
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
    fn many_sprites_come_out_sorted_and_whole() {
        let (mut app, jobs) = (app(CameraAngle::ISOMETRIC), jobs());
        for index in 0..MANY_SPRITES {
            // Scattered depths, in no order.
            let scattered = (index * 7_919 % MANY_SPRITES) as f32;
            let texture = if index % 3 == 0 { STONE } else { GRASS };
            spawn(
                &mut app,
                Vec3::new(scattered, -scattered / 2.0, 0.0),
                texture,
            );
        }
        let forward = CameraAngle::ISOMETRIC.axes().forward;
        let list = prepare(&mut app, &jobs);
        assert_eq!(list.instances().len(), MANY_SPRITES as usize);
        let depths: Vec<f32> = positions(list).iter().map(|at| at.dot(forward)).collect();
        assert!(depths.windows(2).all(|pair| pair[0] >= pair[1]));
        let drawn: u32 = list
            .batches()
            .iter()
            .map(|batch| batch.instances.len() as u32)
            .sum();
        assert_eq!(drawn, MANY_SPRITES);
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
            ..Sprite::new(GRASS, Vec2::new(0.5, 2.0))
        };
        app.world_mut().spawn((Position::new(Vec3::X), sprite));
        let list = prepare(&mut app, &jobs);
        assert_eq!(
            list.instances(),
            [SpriteInstance {
                position: Vec3::X,
                tint: sprite.tint,
                size: sprite.size,
                anchor: sprite.anchor,
                region_min: sprite.region.min,
                region_max: sprite.region.max,
            }]
        );
        assert_eq!(batches(list), [(GRASS, 0..1)]);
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
