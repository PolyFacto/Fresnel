//! Batches: the sprites of a frame, ordered for the opaque pass and for the transparency pass,
//! and grouped into draw calls.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use fresnel_ecs::Entity;

/// A sprite as the shader reads it from the instance buffer: the rectangle it covers on the
/// screen, in reference pixels, and its depth in the depth buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct SpriteInstance {
    /// The screen position of the top left corner of the image.
    pub(crate) origin: [f32; 2],
    /// The size of the image on the screen.
    pub(crate) size: [f32; 2],
    /// The depth of the sprite in the depth buffer, from `0.0` at the back towards `1.0` at the
    /// front: its rank in the frame, not a distance. Set by [`SpriteBatches::build`].
    pub(crate) depth: f32,
}

/// A sprite to draw this frame, before sorting.
#[derive(Clone, Copy, Debug)]
struct DrawItem {
    /// The depth of the world position of the sprite: of two sprites on the same pixel, the
    /// one with the greater depth is in front.
    depth: f32,
    /// The index of the handle of the image, which names its texture.
    texture: u32,
    /// The entity of the sprite, which tells apart the sprites of equal depth and image.
    entity: Entity,
    instance: SpriteInstance,
}

/// One draw call: consecutive instances that share a texture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Batch {
    /// The index of the handle of the image, which names its texture.
    pub(crate) texture: u32,
    /// The instances drawn, in the instance buffer.
    pub(crate) instances: Range<u32>,
}

/// The sprites of a frame, grouped into batches for the two passes that draw them.
///
/// The sprites of a frame are in one total order, from the back to the front: by depth, then by
/// image, then by entity. Each sprite has its rank in that order as its depth in the depth
/// buffer, so that no two sprites share a depth, and both passes put them in the same order:
///
/// - The opaque pass draws the opaque pixels of every sprite. The depth buffer puts them in
///   front of each other, so the sprites are only grouped by texture, one batch per texture.
/// - The transparency pass then draws the semi-transparent pixels of every sprite, blended over
///   what is behind them. The depth buffer cannot order them, so the sprites are drawn back to
///   front.
///
/// The instance buffer holds the sprites twice: in the order of the transparency pass, then in
/// the order of the opaque pass.
///
/// Its vectors are cleared and reused from frame to frame, so that a frame allocates only when
/// it draws more sprites than any frame before.
#[derive(Debug, Default)]
pub(crate) struct SpriteBatches {
    items: Vec<DrawItem>,
    instances: Vec<SpriteInstance>,
    opaque: Vec<Batch>,
    transparent: Vec<Batch>,
}

impl SpriteBatches {
    /// Forgets the sprites of the previous frame.
    pub(crate) fn clear(&mut self) {
        self.items.clear();
        self.instances.clear();
        self.opaque.clear();
        self.transparent.clear();
    }

    /// Adds the sprite of `entity` to draw this frame, at the depth `depth` of its world
    /// position.
    pub(crate) fn push(
        &mut self,
        depth: f32,
        texture: u32,
        entity: Entity,
        instance: SpriteInstance,
    ) {
        self.items.push(DrawItem {
            depth,
            texture,
            entity,
            instance,
        });
    }

    /// Sets the depth of each sprite in the depth buffer, then orders and groups the sprites for
    /// the transparency pass and for the opaque pass.
    ///
    /// The sprites are ordered from the back to the front by depth, then by texture index, then
    /// by entity: of two sprites of equal depth, the one of the greater texture index is in
    /// front, in both passes. A non-finite depth only moves its own sprite to the back or to the
    /// front.
    pub(crate) fn build(&mut self) {
        self.items.sort_unstable_by(|a, b| {
            a.depth
                .total_cmp(&b.depth)
                .then(a.texture.cmp(&b.texture))
                .then(a.entity.cmp(&b.entity))
        });
        let count = self.items.len();
        for (rank, item) in self.items.iter_mut().enumerate() {
            item.instance.depth = buffer_depth(rank, count);
        }
        Self::append(&self.items, &mut self.instances, &mut self.transparent);

        self.items.sort_unstable_by_key(|item| item.texture);
        Self::append(&self.items, &mut self.instances, &mut self.opaque);
    }

    /// Appends `items` to `instances`, in their order, and groups the consecutive ones that
    /// share a texture into one batch each.
    fn append(items: &[DrawItem], instances: &mut Vec<SpriteInstance>, batches: &mut Vec<Batch>) {
        let mut start = instance_index(instances.len());
        instances.extend(items.iter().map(|item| item.instance));
        for run in items.chunk_by(|a, b| a.texture == b.texture) {
            let end = start + instance_index(run.len());
            batches.push(Batch {
                texture: run[0].texture,
                instances: start..end,
            });
            start = end;
        }
    }

    /// The instances of the sprites: in the order of the transparency pass, then in the order of
    /// the opaque pass.
    pub(crate) fn instances(&self) -> &[SpriteInstance] {
        &self.instances
    }

    /// The batches of the opaque pass, in the order they are drawn.
    pub(crate) fn opaque(&self) -> &[Batch] {
        &self.opaque
    }

    /// The batches of the transparency pass, back to front.
    pub(crate) fn transparent(&self) -> &[Batch] {
        &self.transparent
    }
}

/// A count or an index of instances, as the draw calls take it.
fn instance_index(count: usize) -> u32 {
    u32::try_from(count).expect("fewer than 2^32 sprites per frame")
}

/// The depth in the depth buffer of the sprite of rank `rank`, from the back, among the `count`
/// sprites of a frame.
///
/// The depth of a world position has no bounds, can be negative or not finite: the depth buffer
/// holds the order of the sprites instead, which keeps them apart whatever their depths. The
/// ranks give distinct depths up to 2^24 sprites per frame, the precision of an `f32`.
#[expect(
    clippy::cast_precision_loss,
    reason = "exact up to 2^24 sprites per frame, far more than a frame draws"
)]
fn buffer_depth(rank: usize, count: usize) -> f32 {
    rank as f32 / count as f32
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::World;
    use fresnel_math::WorldPos;

    use super::*;
    use crate::Camera;

    fn instance(x: f32) -> SpriteInstance {
        SpriteInstance {
            origin: [x, 0.0],
            size: [1.0, 1.0],
            depth: 0.0,
        }
    }

    /// `count` entities, in increasing order.
    fn entities(count: usize) -> Vec<Entity> {
        let mut world = World::new();
        (0..count)
            .map(|_| world.spawn(Camera::new(WorldPos::ZERO)))
            .collect()
    }

    /// Builds the batches of sprites given as `(depth, texture, x)`, `x` naming each sprite. The
    /// entities of the sprites are in the order of `items`.
    fn build(items: &[(f32, u32, f32)]) -> SpriteBatches {
        let mut batches = SpriteBatches::default();
        for (&(depth, texture, x), entity) in items.iter().zip(entities(items.len())) {
            batches.push(depth, texture, entity, instance(x));
        }
        batches.build();
        batches
    }

    /// The instances drawn by `batches`, in their order.
    fn drawn_instances<'a>(
        sprites: &'a SpriteBatches,
        batches: &'a [Batch],
    ) -> impl Iterator<Item = &'a SpriteInstance> {
        batches.iter().flat_map(|batch| {
            &sprites.instances()[batch.instances.start as usize..batch.instances.end as usize]
        })
    }

    /// The sprites drawn by `batches`, named by their `x`.
    fn drawn(sprites: &SpriteBatches, batches: &[Batch]) -> Vec<f32> {
        drawn_instances(sprites, batches)
            .map(|instance| instance.origin[0])
            .collect()
    }

    /// The depths in the depth buffer of the sprites drawn by `batches`, by their `x`.
    fn depths(sprites: &SpriteBatches, batches: &[Batch]) -> Vec<(f32, f32)> {
        let mut depths: Vec<(f32, f32)> = drawn_instances(sprites, batches)
            .map(|instance| (instance.origin[0], instance.depth))
            .collect();
        depths.sort_by(|a, b| a.0.total_cmp(&b.0));
        depths
    }

    fn batch(texture: u32, instances: Range<u32>) -> Batch {
        Batch { texture, instances }
    }

    #[test]
    fn depth_is_the_rank_from_the_back_to_the_front() {
        let sprites = build(&[(3.0, 0, 3.0), (-1.0, 0, -1.0), (2.0, 0, 2.0), (0.0, 0, 0.0)]);
        let depths: Vec<f32> = drawn_instances(&sprites, sprites.transparent())
            .map(|instance| instance.depth)
            .collect();
        assert_eq!(depths, [0.0, 0.25, 0.5, 0.75]);
    }

    #[test]
    fn every_sprite_has_a_distinct_depth_shared_by_both_passes() {
        let sprites = build(&[
            (1.0, 2, 0.0),
            (1.0, 1, 1.0),
            (1.0, 2, 2.0),
            (0.0, 1, 3.0),
            (1.0, 1, 4.0),
            (1.0e5, 2, 5.0),
        ]);
        let transparent = depths(&sprites, sprites.transparent());
        assert_eq!(transparent, depths(&sprites, sprites.opaque()));
        let mut distinct: Vec<f32> = transparent.iter().map(|&(_, depth)| depth).collect();
        distinct.sort_by(f32::total_cmp);
        distinct.dedup();
        assert_eq!(distinct.len(), transparent.len());
        // The transparency pass draws them in the order of their depths in the depth buffer.
        let ranks: Vec<f32> = drawn_instances(&sprites, sprites.transparent())
            .map(|instance| instance.depth)
            .collect();
        assert!(ranks.is_sorted_by(|a, b| a < b));
    }

    #[test]
    fn sprites_of_equal_depth_are_ordered_by_image_then_by_entity() {
        let [first, second, third] = entities(3)[..] else {
            unreachable!()
        };
        let items = [
            (2, third, 0.0),
            (1, second, 1.0),
            (2, first, 2.0),
            (1, first, 3.0),
        ];
        for reversed in [false, true] {
            let mut sprites = SpriteBatches::default();
            let mut ordered = items.to_vec();
            if reversed {
                ordered.reverse();
            }
            for (texture, entity, x) in ordered {
                sprites.push(1.0, texture, entity, instance(x));
            }
            sprites.build();
            assert_eq!(drawn(&sprites, sprites.transparent()), [3.0, 1.0, 2.0, 0.0]);
        }
    }

    #[test]
    fn non_finite_depth_does_not_change_the_order_of_the_others() {
        let finite = [(3.0, 0, 3.0), (-1.0, 0, -1.0), (2.0, 0, 2.0), (0.0, 0, 0.0)];
        // Named 9.0, the sprite of non-finite depth goes to the front, or to the back.
        let at_front = [-1.0, 0.0, 2.0, 3.0, 9.0];
        let at_back = [9.0, -1.0, 0.0, 2.0, 3.0];
        for (depth, order) in [
            (f32::INFINITY, at_front),
            (f32::NAN, at_front),
            (f32::NEG_INFINITY, at_back),
        ] {
            let mut items = finite.to_vec();
            items.insert(2, (depth, 0, 9.0));
            let sprites = build(&items);
            assert_eq!(drawn(&sprites, sprites.transparent()), order);
            let ranks: Vec<f32> = drawn_instances(&sprites, sprites.transparent())
                .map(|instance| instance.depth)
                .collect();
            assert!(ranks.is_sorted_by(|a, b| a < b));
        }
    }

    #[test]
    fn opaque_pass_groups_the_sprites_by_texture_whatever_their_depth() {
        let sprites = build(&[
            (0.0, 7, 0.0),
            (1.0, 3, 1.0),
            (2.0, 7, 2.0),
            (3.0, 3, 3.0),
            (4.0, 7, 4.0),
        ]);
        // The instances of the opaque pass follow the 5 of the transparency pass.
        assert_eq!(sprites.opaque(), [batch(3, 5..7), batch(7, 7..10)]);
        let mut first = drawn(&sprites, &sprites.opaque()[..1]);
        first.sort_by(f32::total_cmp);
        assert_eq!(first, [1.0, 3.0]);
    }

    #[test]
    fn transparency_pass_draws_the_sprites_back_to_front() {
        let sprites = build(&[(3.0, 0, 3.0), (-1.0, 0, -1.0), (2.0, 0, 2.0), (0.5, 0, 0.5)]);
        assert_eq!(
            drawn(&sprites, sprites.transparent()),
            [-1.0, 0.5, 2.0, 3.0]
        );
    }

    #[test]
    fn transparency_pass_batches_the_consecutive_sprites_of_a_texture() {
        let sprites = build(&[
            (0.0, 7, 0.0),
            (1.0, 7, 1.0),
            (2.0, 3, 2.0),
            (3.0, 7, 3.0),
            (4.0, 7, 4.0),
        ]);
        assert_eq!(
            sprites.transparent(),
            [batch(7, 0..2), batch(3, 2..3), batch(7, 3..5)]
        );
    }

    #[test]
    fn sprites_of_equal_depth_are_grouped_by_texture() {
        let sprites = build(&[(1.0, 2, 0.0), (1.0, 1, 0.0), (1.0, 2, 0.0), (1.0, 1, 0.0)]);
        assert_eq!(sprites.transparent(), [batch(1, 0..2), batch(2, 2..4)]);
        assert_eq!(sprites.opaque(), [batch(1, 4..6), batch(2, 6..8)]);
    }

    #[test]
    fn clear_forgets_the_previous_frame() {
        let mut sprites = build(&[(0.0, 0, 0.0), (1.0, 1, 1.0)]);
        sprites.clear();
        sprites.push(0.0, 4, entities(1)[0], instance(9.0));
        sprites.build();
        assert_eq!(sprites.instances(), [instance(9.0), instance(9.0)]);
        assert_eq!(sprites.transparent(), [batch(4, 0..1)]);
        assert_eq!(sprites.opaque(), [batch(4, 1..2)]);
    }

    #[test]
    fn no_sprite_gives_no_batch() {
        let sprites = build(&[]);
        assert_eq!(sprites.instances(), []);
        assert_eq!(sprites.opaque(), []);
        assert_eq!(sprites.transparent(), []);
    }

    #[test]
    fn instance_matches_the_layout_of_the_shader() {
        assert_eq!(size_of::<SpriteInstance>(), 20);
    }
}
