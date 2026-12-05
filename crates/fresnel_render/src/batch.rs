//! Batches: the sprites of a frame, ordered for the opaque pass and for the transparency pass,
//! and grouped into draw calls.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};

/// A sprite as the shader reads it from the instance buffer: the rectangle it covers on the
/// screen, in reference pixels, and its depth in the depth buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct SpriteInstance {
    /// The screen position of the top left corner of the image.
    pub(crate) origin: [f32; 2],
    /// The size of the image on the screen.
    pub(crate) size: [f32; 2],
    /// The depth of the sprite in the depth buffer, from `0.0` at the back to `1.0` at the front.
    /// Set by [`SpriteBatches::build`].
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
/// - The opaque pass draws the opaque pixels of every sprite. The depth buffer puts them in
///   front of each other, so the sprites are only grouped by texture, one batch per texture.
/// - The transparency pass then draws the semi-transparent pixels of every sprite, blended over
///   what is behind them. The depth buffer cannot order them, so the sprites are sorted back to
///   front.
///
/// The instance buffer holds the sprites twice: in the order of the opaque pass, then in the
/// order of the transparency pass.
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

    /// Adds a sprite to draw this frame, at the depth `depth` of its world position.
    pub(crate) fn push(&mut self, depth: f32, texture: u32, instance: SpriteInstance) {
        self.items.push(DrawItem {
            depth,
            texture,
            instance,
        });
    }

    /// Sets the depth of each sprite in the depth buffer, then orders and groups the sprites for
    /// the opaque pass and for the transparency pass.
    ///
    /// Of two sprites of equal depth, the one of the greater texture index is drawn last, in
    /// front, in both passes.
    pub(crate) fn build(&mut self) {
        let range = DepthRange::of(self.items.iter().map(|item| item.depth));
        for item in &mut self.items {
            item.instance.depth = range.to_buffer(item.depth);
        }

        self.items.sort_unstable_by_key(|item| item.texture);
        Self::append(&self.items, &mut self.instances, &mut self.opaque);

        self.items
            .sort_unstable_by(|a, b| a.depth.total_cmp(&b.depth).then(a.texture.cmp(&b.texture)));
        Self::append(&self.items, &mut self.instances, &mut self.transparent);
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

    /// The instances of the sprites: in the order of the opaque pass, then in the order of the
    /// transparency pass.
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

/// The depths of the world positions of the sprites of a frame, from the back to the front.
///
/// The depth of a world position has no bounds, and can be negative: each frame maps the depths
/// of its sprites to the range of the depth buffer, `[0.0, 1.0]`, so that the buffer keeps its
/// whole precision whatever the size of the world.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DepthRange {
    /// The depth of the sprite at the back, mapped to `0.0`.
    back: f32,
    /// How much the depth in the buffer grows for one unit of the depth of a world position.
    scale: f32,
}

impl DepthRange {
    /// The range of `depths`. Empty, or all equal, they are all mapped to `0.0`.
    fn of(depths: impl Iterator<Item = f32>) -> Self {
        let (back, front) = depths.fold((f32::INFINITY, f32::NEG_INFINITY), |(back, front), d| {
            (back.min(d), front.max(d))
        });
        let extent = front - back;
        Self {
            back: if back.is_finite() { back } else { 0.0 },
            scale: if extent > 0.0 && extent.is_finite() {
                extent.recip()
            } else {
                0.0
            },
        }
    }

    /// The depth in the buffer of `depth`, the depth of a world position in the range.
    fn to_buffer(self, depth: f32) -> f32 {
        ((depth - self.back) * self.scale).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(x: f32) -> SpriteInstance {
        SpriteInstance {
            origin: [x, 0.0],
            size: [1.0, 1.0],
            depth: 0.0,
        }
    }

    /// Builds the batches of sprites given as `(depth, texture, x)`, `x` naming each sprite.
    fn build(items: &[(f32, u32, f32)]) -> SpriteBatches {
        let mut batches = SpriteBatches::default();
        for &(depth, texture, x) in items {
            batches.push(depth, texture, instance(x));
        }
        batches.build();
        batches
    }

    /// The sprites drawn by `batches`, named by their `x`.
    fn drawn(sprites: &SpriteBatches, batches: &[Batch]) -> Vec<f32> {
        batches
            .iter()
            .flat_map(|batch| {
                &sprites.instances()[batch.instances.start as usize..batch.instances.end as usize]
            })
            .map(|instance| instance.origin[0])
            .collect()
    }

    fn batch(texture: u32, instances: Range<u32>) -> Batch {
        Batch { texture, instances }
    }

    #[test]
    fn depth_is_mapped_from_the_back_to_the_front_of_the_frame() {
        let sprites = build(&[(3.0, 0, 3.0), (-1.0, 0, -1.0), (2.0, 0, 2.0), (0.0, 0, 0.0)]);
        // The transparency pass draws them back to front.
        let start = sprites.transparent()[0].instances.start as usize;
        let depths: Vec<f32> = sprites.instances()[start..]
            .iter()
            .map(|instance| instance.depth)
            .collect();
        assert_eq!(depths, [0.0, 0.25, 0.75, 1.0]);
    }

    #[test]
    fn depth_keeps_its_order_far_from_the_origin() {
        let range = DepthRange::of([1.0e5, 1.0e5 + 0.5, 1.0e5 + 1.0].into_iter());
        assert_eq!(range.to_buffer(1.0e5), 0.0);
        assert_eq!(range.to_buffer(1.0e5 + 0.5), 0.5);
        assert_eq!(range.to_buffer(1.0e5 + 1.0), 1.0);
    }

    #[test]
    fn equal_depths_are_all_at_the_back() {
        let range = DepthRange::of([4.0, 4.0].into_iter());
        assert_eq!(range.to_buffer(4.0), 0.0);
        assert_eq!(DepthRange::of(std::iter::empty()).to_buffer(0.0), 0.0);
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
        assert_eq!(sprites.opaque(), [batch(3, 0..2), batch(7, 2..5)]);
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
        // The instances of the transparency pass follow the 5 of the opaque pass.
        assert_eq!(
            sprites.transparent(),
            [batch(7, 5..7), batch(3, 7..8), batch(7, 8..10)]
        );
    }

    #[test]
    fn sprites_of_equal_depth_are_grouped_by_texture() {
        let sprites = build(&[(1.0, 2, 0.0), (1.0, 1, 0.0), (1.0, 2, 0.0), (1.0, 1, 0.0)]);
        assert_eq!(sprites.opaque(), [batch(1, 0..2), batch(2, 2..4)]);
        assert_eq!(sprites.transparent(), [batch(1, 4..6), batch(2, 6..8)]);
    }

    #[test]
    fn clear_forgets_the_previous_frame() {
        let mut sprites = build(&[(0.0, 0, 0.0), (1.0, 1, 1.0)]);
        sprites.clear();
        sprites.push(0.0, 4, instance(9.0));
        sprites.build();
        assert_eq!(sprites.instances(), [instance(9.0), instance(9.0)]);
        assert_eq!(sprites.opaque(), [batch(4, 0..1)]);
        assert_eq!(sprites.transparent(), [batch(4, 1..2)]);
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
