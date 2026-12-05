//! Batches: the sprites of a frame, sorted and grouped into draw calls.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};

/// A sprite as the shader reads it from the instance buffer: the rectangle it covers on the
/// screen, in reference pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct SpriteInstance {
    /// The screen position of the top left corner of the image.
    pub(crate) origin: [f32; 2],
    /// The size of the image on the screen.
    pub(crate) size: [f32; 2],
}

/// A sprite to draw this frame, before sorting.
#[derive(Clone, Copy, Debug)]
struct DrawItem {
    /// Of two sprites, the one with the greater depth is drawn last, in front.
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

/// The sprites of a frame, sorted back to front and grouped into batches.
///
/// Its vectors are cleared and reused from frame to frame, so that a frame allocates only when
/// it draws more sprites than any frame before.
#[derive(Debug, Default)]
pub(crate) struct SpriteBatches {
    items: Vec<DrawItem>,
    instances: Vec<SpriteInstance>,
    batches: Vec<Batch>,
}

impl SpriteBatches {
    /// Forgets the sprites of the previous frame.
    pub(crate) fn clear(&mut self) {
        self.items.clear();
        self.instances.clear();
        self.batches.clear();
    }

    /// Adds a sprite to draw this frame.
    pub(crate) fn push(&mut self, depth: f32, texture: u32, instance: SpriteInstance) {
        self.items.push(DrawItem {
            depth,
            texture,
            instance,
        });
    }

    /// Sorts the sprites back to front, then groups the consecutive sprites that share a
    /// texture into one batch each.
    ///
    /// The sprites of equal depth are ordered by texture, so that they share batches.
    pub(crate) fn build(&mut self) {
        // TODO(#40): sort only the semi-transparent pixels, once the depth buffer orders the
        // opaque ones.
        self.items
            .sort_unstable_by(|a, b| a.depth.total_cmp(&b.depth).then(a.texture.cmp(&b.texture)));
        self.instances
            .extend(self.items.iter().map(|item| item.instance));
        let mut start = 0;
        for run in self.items.chunk_by(|a, b| a.texture == b.texture) {
            let end = start + u32::try_from(run.len()).expect("fewer than 2^32 sprites per frame");
            self.batches.push(Batch {
                texture: run[0].texture,
                instances: start..end,
            });
            start = end;
        }
    }

    /// The instances of the sprites, in the order they are drawn.
    pub(crate) fn instances(&self) -> &[SpriteInstance] {
        &self.instances
    }

    /// The batches, in the order they are drawn.
    pub(crate) fn batches(&self) -> &[Batch] {
        &self.batches
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(x: f32) -> SpriteInstance {
        SpriteInstance {
            origin: [x, 0.0],
            size: [1.0, 1.0],
        }
    }

    fn build(items: &[(f32, u32, f32)]) -> SpriteBatches {
        let mut batches = SpriteBatches::default();
        for &(depth, texture, x) in items {
            batches.push(depth, texture, instance(x));
        }
        batches.build();
        batches
    }

    #[test]
    fn sprites_are_drawn_back_to_front() {
        let batches = build(&[(3.0, 0, 3.0), (-1.0, 0, -1.0), (2.0, 0, 2.0), (0.5, 0, 0.5)]);
        let order: Vec<f32> = batches.instances().iter().map(|i| i.origin[0]).collect();
        assert_eq!(order, [-1.0, 0.5, 2.0, 3.0]);
    }

    #[test]
    fn consecutive_sprites_of_a_texture_share_a_batch() {
        let batches = build(&[
            (0.0, 7, 0.0),
            (1.0, 7, 1.0),
            (2.0, 3, 2.0),
            (3.0, 7, 3.0),
            (4.0, 7, 4.0),
        ]);
        assert_eq!(
            batches.batches(),
            [
                Batch {
                    texture: 7,
                    instances: 0..2
                },
                Batch {
                    texture: 3,
                    instances: 2..3
                },
                Batch {
                    texture: 7,
                    instances: 3..5
                },
            ]
        );
    }

    #[test]
    fn sprites_of_equal_depth_are_grouped_by_texture() {
        let batches = build(&[(1.0, 2, 0.0), (1.0, 1, 0.0), (1.0, 2, 0.0), (1.0, 1, 0.0)]);
        assert_eq!(
            batches.batches(),
            [
                Batch {
                    texture: 1,
                    instances: 0..2
                },
                Batch {
                    texture: 2,
                    instances: 2..4
                },
            ]
        );
    }

    #[test]
    fn clear_forgets_the_previous_frame() {
        let mut batches = build(&[(0.0, 0, 0.0), (1.0, 1, 1.0)]);
        batches.clear();
        batches.push(0.0, 4, instance(9.0));
        batches.build();
        assert_eq!(batches.instances(), [instance(9.0)]);
        assert_eq!(
            batches.batches(),
            [Batch {
                texture: 4,
                instances: 0..1
            }]
        );
    }

    #[test]
    fn no_sprite_gives_no_batch() {
        let batches = build(&[]);
        assert_eq!(batches.instances(), []);
        assert_eq!(batches.batches(), []);
    }

    #[test]
    fn instance_matches_the_layout_of_the_shader() {
        assert_eq!(size_of::<SpriteInstance>(), 16);
    }
}
