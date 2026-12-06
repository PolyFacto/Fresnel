//! Batches: the sprites of a frame, ordered for the opaque pass and for the transparency pass,
//! and grouped into draw calls, with the groups of particles among them in the transparency
//! pass.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use fresnel_ecs::Entity;

use crate::Orientation;
use crate::particle_batch::{ParticleBatch, ParticleRun};

/// How far a sprite is moved towards the camera, in tiles, to break a tie: once if it is upright,
/// and once for each sprite of the same depth and orientation before it in the order of the
/// frame. A small fraction of a pixel, between a tenth and a hundredth for the usual sizes of
/// tiles, which the depth buffer still tells apart around the camera (see `depth.wgsl`).
const TIE_DEPTH_TILES: f32 = 1.0e-3;

/// A sprite as the shader reads it from the instance buffer: the rectangle it covers on the
/// screen, in reference pixels, the depth of its pixels, and the part of its image it draws.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct SpriteInstance {
    /// The screen position of the top left corner of the image.
    pub(crate) origin: [f32; 2],
    /// The size of the image on the screen.
    pub(crate) size: [f32; 2],
    /// The depth of the pixels of the sprite, which grows towards the camera, in tiles, measured
    /// from the depth of the camera: the depth of the top edge of the image, then how much it
    /// grows from one reference pixel to the one below it on the screen.
    pub(crate) depth: [f32; 2],
    /// The part of the image drawn, in texture coordinates, from `0.0` to `1.0`: its top left
    /// corner, then its bottom right corner.
    pub(crate) uv: [f32; 4],
}

/// The index of the depth map of the sprites without one, in [`SpriteTextures`].
///
/// Indices rather than `Option`s, which would make each sprite of the frame larger.
pub(crate) const NO_DEPTH_MAP: u32 = u32::MAX;

/// The index of the normal map of the upright sprites without one, in [`SpriteTextures`]: they
/// face the camera.
pub(crate) const NO_NORMAL_MAP_UPRIGHT: u32 = u32::MAX;

/// The index of the normal map of the flat sprites without one, in [`SpriteTextures`]: they face
/// up the world.
pub(crate) const NO_NORMAL_MAP_FLAT: u32 = u32::MAX - 1;

/// The index of the ORM map of the sprites without one, in [`SpriteTextures`].
pub(crate) const NO_ORM_MAP: u32 = u32::MAX;

/// The index of the normal map of the sprites of `orientation` without one, in
/// [`SpriteTextures`]: their default normal follows their orientation.
pub(crate) fn no_normal_map(orientation: Orientation) -> u32 {
    match orientation {
        Orientation::Flat => NO_NORMAL_MAP_FLAT,
        Orientation::Upright => NO_NORMAL_MAP_UPRIGHT,
    }
}

/// The textures a sprite is drawn with, by the indices of their handles: the textures a batch
/// shares.
///
/// Ordered by image, then by depth map, then by normal map, then by ORM map, the sprites without
/// one of them last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct SpriteTextures {
    /// The index of the handle of the image.
    pub(crate) image: u32,
    /// The index of the handle of the depth map, or [`NO_DEPTH_MAP`] for a sprite without one.
    pub(crate) depth_map: u32,
    /// The index of the handle of the normal map, or [`no_normal_map`] of its orientation for a
    /// sprite without one.
    pub(crate) normal_map: u32,
    /// The index of the handle of the ORM map, or [`NO_ORM_MAP`] for a sprite without one.
    pub(crate) orm_map: u32,
}

/// A sprite to draw this frame, before sorting.
#[derive(Clone, Copy, Debug)]
struct DrawItem {
    /// The depth of the world position of the sprite, which orders the sprites from the back to
    /// the front.
    depth: f32,
    /// How the sprite stands in the world: of two sprites of equal depth, the upright one is in
    /// front.
    orientation: Orientation,
    /// The textures of the sprite.
    textures: SpriteTextures,
    /// The entity of the sprite, which tells apart the sprites of equal depth and textures.
    entity: Entity,
    instance: SpriteInstance,
}

/// One draw call of sprites: consecutive instances that share their textures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Batch {
    /// The textures of the instances.
    pub(crate) textures: SpriteTextures,
    /// The instances drawn, in the instance buffer.
    pub(crate) instances: Range<u32>,
}

/// One draw call of the transparency pass: sprites, or particles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TransparentBatch {
    /// Sprites, from the instance buffer of the sprites.
    Sprites(Batch),
    /// Particles, from the instance buffer of the particles.
    Particles(ParticleBatch),
}

/// The sprites of a frame, grouped into batches for the two passes that draw them.
///
/// The sprites of a frame are in one total order, from the back to the front: by the depth of
/// their world position, then flat before upright, then by image, then by depth map, then by
/// normal map, then by ORM map, then by entity. Each pixel of a sprite has its own depth, from the world position and the orientation
/// of the sprite (see [`Orientation`]), and from its depth map, and both passes compare these
/// depths:
///
/// - The opaque pass draws the opaque pixels of every sprite. The depth buffer puts them in
///   front of each other, so the sprites are only grouped by textures, one batch per image and
///   maps.
/// - The transparency pass then draws the semi-transparent pixels of every sprite, blended over
///   what is behind them. The depth buffer cannot order them, so the sprites are drawn back to
///   front. The groups of particles are drawn among them, each one as a whole, at the depth of
///   its position: after the sprites of the same depth, which it is in front of.
///
/// Two upright sprites of the same depth lie on the same plane, as do two flat sprites at the
/// same position: their pixels would have the same depth, and each pass would order them its
/// own way. Each of them is moved towards the camera by [`TIE_DEPTH_TILES`] for each sprite of
/// the same depth and orientation before it in the order of the frame, so that both passes
/// follow that order. An upright sprite is also moved once, so that it is in front of the floor
/// it stands on, on the row of its anchor.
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
    transparent: Vec<TransparentBatch>,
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
        orientation: Orientation,
        textures: SpriteTextures,
        entity: Entity,
        instance: SpriteInstance,
    ) {
        self.items.push(DrawItem {
            depth,
            orientation,
            textures,
            entity,
            instance,
        });
    }

    /// Breaks the ties between the depths of the sprites, then orders and groups the sprites for
    /// the transparency pass, among the groups of particles `particles`, and for the opaque pass.
    ///
    /// The sprites are ordered from the back to the front by depth, then flat before upright,
    /// then by textures, then by entity: of two sprites of equal depth and orientation, the one
    /// of the greater image index is in front, in both passes. A non-finite depth only
    /// moves its own sprite to the back or to the front of the transparency pass.
    ///
    /// `particles` are sorted from the back to the front (see
    /// [`ParticleBatches`](crate::particle_batch::ParticleBatches)). Each one is drawn after
    /// the sprites of its depth or behind it, and before those in front of it. Consecutive groups
    /// that share their image and their blending are drawn by one draw call.
    pub(crate) fn build(&mut self, particles: &[ParticleRun]) {
        self.items.sort_unstable_by(|a, b| {
            a.depth
                .total_cmp(&b.depth)
                .then(a.orientation.cmp(&b.orientation))
                .then(a.textures.cmp(&b.textures))
                .then(a.entity.cmp(&b.entity))
        });
        for run in self.items.chunk_by_mut(|a, b| {
            a.depth.total_cmp(&b.depth).is_eq() && a.orientation == b.orientation
        }) {
            let upright = u16::from(run[0].orientation == Orientation::Upright);
            let mut steps = f32::from(upright);
            for item in run {
                item.instance.depth[0] += steps * TIE_DEPTH_TILES;
                steps += 1.0;
            }
        }
        let mut behind = 0;
        for run in particles {
            // The sprites behind the group, or of its depth, which it is in front of.
            let count = self.items[behind..]
                .partition_point(|item| item.depth.total_cmp(&run.depth).is_le());
            let sprites = &self.items[behind..behind + count];
            Self::append(
                sprites,
                &mut self.instances,
                &mut self.transparent,
                TransparentBatch::Sprites,
            );
            behind += count;
            match self.transparent.last_mut() {
                Some(TransparentBatch::Particles(last))
                    if last.image == run.batch.image
                        && last.blend == run.batch.blend
                        && last.instances.end == run.batch.instances.start =>
                {
                    last.instances.end = run.batch.instances.end;
                }
                _ => self
                    .transparent
                    .push(TransparentBatch::Particles(run.batch.clone())),
            }
        }
        Self::append(
            &self.items[behind..],
            &mut self.instances,
            &mut self.transparent,
            TransparentBatch::Sprites,
        );

        self.items.sort_unstable_by_key(|item| item.textures);
        Self::append(
            &self.items,
            &mut self.instances,
            &mut self.opaque,
            std::convert::identity,
        );
    }

    /// Appends `items` to `instances`, in their order, and groups the consecutive ones that
    /// share their textures into one batch each, pushed to `batches` as `wrap` makes it.
    fn append<B>(
        items: &[DrawItem],
        instances: &mut Vec<SpriteInstance>,
        batches: &mut Vec<B>,
        wrap: impl Fn(Batch) -> B,
    ) {
        let mut start = instance_index(instances.len());
        instances.extend(items.iter().map(|item| item.instance));
        for run in items.chunk_by(|a, b| a.textures == b.textures) {
            let end = start + instance_index(run.len());
            batches.push(wrap(Batch {
                textures: run[0].textures,
                instances: start..end,
            }));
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

    /// The batches of the transparency pass, back to front, the groups of particles among the
    /// sprites.
    pub(crate) fn transparent(&self) -> &[TransparentBatch] {
        &self.transparent
    }
}

/// A count or an index of instances, as the draw calls take it.
pub(crate) fn instance_index(count: usize) -> u32 {
    u32::try_from(count).expect("fewer than 2^32 instances per frame")
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::World;
    use fresnel_math::WorldPos;

    use super::*;
    use crate::{Blend, Camera};

    fn instance(x: f32) -> SpriteInstance {
        SpriteInstance {
            origin: [x, 0.0],
            size: [1.0, 1.0],
            depth: [0.0, 0.0],
            uv: [0.0, 0.0, 1.0, 1.0],
        }
    }

    /// `count` entities, in increasing order.
    fn entities(count: usize) -> Vec<Entity> {
        let mut world = World::new();
        (0..count)
            .map(|_| world.spawn(Camera::new(WorldPos::ZERO)))
            .collect()
    }

    /// Builds the batches of flat sprites given as `(depth, texture, x)`, `x` naming each
    /// sprite. The entities of the sprites are in the order of `items`.
    fn build(items: &[(f32, u32, f32)]) -> SpriteBatches {
        let items: Vec<_> = items
            .iter()
            .map(|&(depth, texture, x)| (depth, Orientation::Flat, texture, x))
            .collect();
        build_oriented(&items)
    }

    /// Builds the batches of sprites given as `(depth, orientation, texture, x)`, `x` naming each
    /// sprite. The entities of the sprites are in the order of `items`.
    fn build_oriented(items: &[(f32, Orientation, u32, f32)]) -> SpriteBatches {
        let mut batches = SpriteBatches::default();
        for (&(depth, orientation, texture, x), entity) in items.iter().zip(entities(items.len())) {
            batches.push(depth, orientation, image(texture), entity, instance(x));
        }
        batches.build(&[]);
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

    /// The batches of sprites of the transparency pass of `sprites`.
    fn transparent(sprites: &SpriteBatches) -> Vec<Batch> {
        sprites
            .transparent()
            .iter()
            .filter_map(|batch| match batch {
                TransparentBatch::Sprites(batch) => Some(batch.clone()),
                TransparentBatch::Particles(_) => None,
            })
            .collect()
    }

    /// The sprites drawn by `batches`, named by their `x`.
    fn drawn(sprites: &SpriteBatches, batches: &[Batch]) -> Vec<f32> {
        drawn_instances(sprites, batches)
            .map(|instance| instance.origin[0])
            .collect()
    }

    /// How far each sprite drawn by `batches` was moved towards the camera, in ties, by its `x`.
    fn ties(sprites: &SpriteBatches, batches: &[Batch]) -> Vec<(f32, f32)> {
        let mut ties: Vec<(f32, f32)> = drawn_instances(sprites, batches)
            .map(|instance| (instance.origin[0], instance.depth[0] / TIE_DEPTH_TILES))
            .collect();
        ties.sort_by(|a, b| a.0.total_cmp(&b.0));
        ties
    }

    /// The textures of a sprite of the image `image`, without a map.
    fn image(image: u32) -> SpriteTextures {
        textures(image, NO_DEPTH_MAP, NO_NORMAL_MAP_UPRIGHT, NO_ORM_MAP)
    }

    /// The textures of a sprite of the image `image` and of the maps of these indices.
    fn textures(image: u32, depth_map: u32, normal_map: u32, orm_map: u32) -> SpriteTextures {
        SpriteTextures {
            image,
            depth_map,
            normal_map,
            orm_map,
        }
    }

    fn batch(texture: u32, instances: Range<u32>) -> Batch {
        Batch {
            textures: image(texture),
            instances,
        }
    }

    #[test]
    fn sprites_of_distinct_depths_keep_their_depth() {
        let sprites = build(&[(3.0, 0, 3.0), (-1.0, 0, -1.0), (2.0, 1, 2.0), (0.0, 0, 0.0)]);
        for (_, ties) in ties(&sprites, &transparent(&sprites)) {
            assert_eq!(ties, 0.0);
        }
    }

    #[test]
    fn sprites_of_equal_depth_and_orientation_are_moved_apart_in_their_order() {
        let sprites = build(&[
            (1.0, 2, 0.0),
            (1.0, 1, 1.0),
            (1.0, 2, 2.0),
            (0.0, 1, 3.0),
            (1.0, 1, 4.0),
        ]);
        // In the order of the frame: 3.0 alone, then 1.0, 4.0, 0.0 and 2.0 at the depth 1.0.
        assert_eq!(
            drawn(&sprites, &transparent(&sprites)),
            [3.0, 1.0, 4.0, 0.0, 2.0]
        );
        let in_transparent = ties(&sprites, &transparent(&sprites));
        assert_eq!(
            in_transparent,
            [(0.0, 2.0), (1.0, 0.0), (2.0, 3.0), (3.0, 0.0), (4.0, 1.0)]
        );
        assert_eq!(in_transparent, ties(&sprites, sprites.opaque()));
    }

    #[test]
    fn upright_sprite_is_in_front_of_a_flat_one_of_equal_depth() {
        // The flat sprite is behind the upright ones, even with a greater image.
        let sprites = build_oriented(&[
            (1.0, Orientation::Upright, 0, 0.0),
            (1.0, Orientation::Flat, 1, 1.0),
            (1.0, Orientation::Upright, 1, 2.0),
        ]);
        assert_eq!(drawn(&sprites, &transparent(&sprites)), [1.0, 0.0, 2.0]);
        assert_eq!(
            ties(&sprites, &transparent(&sprites)),
            [(0.0, 1.0), (1.0, 0.0), (2.0, 2.0)]
        );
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
                sprites.push(
                    1.0,
                    Orientation::Upright,
                    image(texture),
                    entity,
                    instance(x),
                );
            }
            sprites.build(&[]);
            assert_eq!(
                drawn(&sprites, &transparent(&sprites)),
                [3.0, 1.0, 2.0, 0.0]
            );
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
            assert_eq!(drawn(&sprites, &transparent(&sprites)), order);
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
            drawn(&sprites, &transparent(&sprites)),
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
            transparent(&sprites),
            [batch(7, 0..2), batch(3, 2..3), batch(7, 3..5)]
        );
    }

    #[test]
    fn sprites_of_equal_depth_are_grouped_by_texture() {
        let sprites = build(&[(1.0, 2, 0.0), (1.0, 1, 0.0), (1.0, 2, 0.0), (1.0, 1, 0.0)]);
        assert_eq!(transparent(&sprites), [batch(1, 0..2), batch(2, 2..4)]);
        assert_eq!(sprites.opaque(), [batch(1, 4..6), batch(2, 6..8)]);
    }

    #[test]
    fn sprites_are_grouped_by_image_and_depth_map() {
        let textures =
            |image, depth_map| textures(image, depth_map, NO_NORMAL_MAP_UPRIGHT, NO_ORM_MAP);
        let entities = entities(5);
        let mut sprites = SpriteBatches::default();
        for (i, (depth_map, entity)) in [4, NO_DEPTH_MAP, 3, 4, NO_DEPTH_MAP]
            .into_iter()
            .zip(entities)
            .enumerate()
        {
            let x = f32::from(u8::try_from(i).unwrap());
            sprites.push(
                1.0,
                Orientation::Upright,
                textures(2, depth_map),
                entity,
                instance(x),
            );
        }
        sprites.build(&[]);
        let expected = |start| {
            [
                Batch {
                    textures: textures(2, 3),
                    instances: start..start + 1,
                },
                Batch {
                    textures: textures(2, 4),
                    instances: start + 1..start + 3,
                },
                Batch {
                    textures: textures(2, NO_DEPTH_MAP),
                    instances: start + 3..start + 5,
                },
            ]
        };
        assert_eq!(transparent(&sprites), expected(0));
        assert_eq!(sprites.opaque(), expected(5));
        // By depth map, the sprites without one last, then by entity.
        assert_eq!(
            drawn(&sprites, &transparent(&sprites)),
            [2.0, 0.0, 3.0, 1.0, 4.0]
        );
    }

    #[test]
    fn sprites_are_grouped_by_normal_map_then_by_orm_map() {
        let maps = [
            (NO_NORMAL_MAP_UPRIGHT, 6),
            (5, NO_ORM_MAP),
            (5, 6),
            (NO_NORMAL_MAP_FLAT, NO_ORM_MAP),
            (5, 6),
        ];
        let mut sprites = SpriteBatches::default();
        for (i, ((normal_map, orm_map), entity)) in
            maps.into_iter().zip(entities(maps.len())).enumerate()
        {
            let x = f32::from(u8::try_from(i).unwrap());
            let textures = textures(2, NO_DEPTH_MAP, normal_map, orm_map);
            sprites.push(1.0, Orientation::Upright, textures, entity, instance(x));
        }
        sprites.build(&[]);
        let batches: Vec<_> = sprites
            .opaque()
            .iter()
            .map(|batch| {
                let textures = batch.textures;
                (textures.normal_map, textures.orm_map, batch.instances.len())
            })
            .collect();
        assert_eq!(
            batches,
            [
                (5, 6, 2),
                (5, NO_ORM_MAP, 1),
                (NO_NORMAL_MAP_FLAT, NO_ORM_MAP, 1),
                (NO_NORMAL_MAP_UPRIGHT, 6, 1),
            ]
        );
        assert_eq!(
            drawn(&sprites, &transparent(&sprites)),
            [2.0, 4.0, 1.0, 3.0, 0.0]
        );
    }

    #[test]
    fn the_sprites_without_a_normal_map_follow_their_orientation() {
        assert_eq!(no_normal_map(Orientation::Flat), NO_NORMAL_MAP_FLAT);
        assert_eq!(no_normal_map(Orientation::Upright), NO_NORMAL_MAP_UPRIGHT);
        assert_ne!(NO_NORMAL_MAP_FLAT, NO_NORMAL_MAP_UPRIGHT);
    }

    #[test]
    fn clear_forgets_the_previous_frame() {
        let mut sprites = build(&[(0.0, 0, 0.0), (1.0, 1, 1.0)]);
        sprites.clear();
        sprites.push(
            0.0,
            Orientation::Flat,
            image(4),
            entities(1)[0],
            instance(9.0),
        );
        sprites.build(&[]);
        assert_eq!(sprites.instances(), [instance(9.0), instance(9.0)]);
        assert_eq!(transparent(&sprites), [batch(4, 0..1)]);
        assert_eq!(sprites.opaque(), [batch(4, 1..2)]);
    }

    #[test]
    fn no_sprite_gives_no_batch() {
        let sprites = build(&[]);
        assert_eq!(sprites.instances(), []);
        assert_eq!(sprites.opaque(), []);
        assert_eq!(sprites.transparent(), []);
    }

    /// A group of particles at `depth`, of the image `image`, blended by `blend`, whose
    /// instances are `instances`.
    fn run(depth: f32, image: u32, blend: Blend, instances: Range<u32>) -> ParticleRun {
        ParticleRun {
            depth,
            batch: ParticleBatch {
                image,
                blend,
                instances,
            },
        }
    }

    fn particle_draw(image: u32, blend: Blend, instances: Range<u32>) -> TransparentBatch {
        TransparentBatch::Particles(ParticleBatch {
            image,
            blend,
            instances,
        })
    }

    fn sprite_draw(texture: u32, instances: Range<u32>) -> TransparentBatch {
        TransparentBatch::Sprites(batch(texture, instances))
    }

    /// Builds the batches of sprites given as `(depth, orientation, texture, x)` among the
    /// groups of particles `runs`.
    fn build_among(items: &[(f32, Orientation, u32, f32)], runs: &[ParticleRun]) -> SpriteBatches {
        let mut batches = SpriteBatches::default();
        for (&(depth, orientation, texture, x), entity) in items.iter().zip(entities(items.len())) {
            batches.push(depth, orientation, image(texture), entity, instance(x));
        }
        batches.build(runs);
        batches
    }

    #[test]
    fn groups_of_particles_are_drawn_among_the_sprites_by_depth() {
        let flat = Orientation::Flat;
        let sprites = build_among(
            &[
                (4.0, flat, 7, 4.0),
                (0.0, flat, 7, 0.0),
                (2.0, flat, 7, 2.0),
            ],
            &[
                run(1.0, 3, Blend::Alpha, 0..5),
                run(3.0, 3, Blend::Additive, 5..6),
            ],
        );
        assert_eq!(
            sprites.transparent(),
            [
                sprite_draw(7, 0..1),
                particle_draw(3, Blend::Alpha, 0..5),
                sprite_draw(7, 1..2),
                particle_draw(3, Blend::Additive, 5..6),
                sprite_draw(7, 2..3),
            ]
        );
        assert_eq!(drawn(&sprites, &transparent(&sprites)), [0.0, 2.0, 4.0]);
        // The opaque pass draws the sprites only.
        assert_eq!(sprites.opaque(), [batch(7, 3..6)]);
    }

    #[test]
    fn group_is_in_front_of_the_sprites_of_its_depth() {
        let sprites = build_among(
            &[
                (1.0, Orientation::Upright, 7, 0.0),
                (1.5, Orientation::Flat, 7, 1.0),
                (1.0, Orientation::Flat, 8, 2.0),
            ],
            &[run(1.0, 3, Blend::Alpha, 0..1)],
        );
        assert_eq!(
            sprites.transparent(),
            [
                sprite_draw(8, 0..1),
                sprite_draw(7, 1..2),
                particle_draw(3, Blend::Alpha, 0..1),
                sprite_draw(7, 2..3),
            ]
        );
    }

    #[test]
    fn consecutive_groups_of_one_image_and_blending_share_a_draw_call() {
        let sprites = build_among(
            &[(3.0, Orientation::Flat, 7, 0.0)],
            &[
                run(1.0, 3, Blend::Alpha, 0..2),
                run(1.5, 3, Blend::Alpha, 2..4),
                run(2.0, 3, Blend::Additive, 4..5),
                run(2.5, 4, Blend::Additive, 5..6),
                run(3.5, 4, Blend::Additive, 6..7),
            ],
        );
        assert_eq!(
            sprites.transparent(),
            [
                particle_draw(3, Blend::Alpha, 0..4),
                particle_draw(3, Blend::Additive, 4..5),
                particle_draw(4, Blend::Additive, 5..6),
                sprite_draw(7, 0..1),
                particle_draw(4, Blend::Additive, 6..7),
            ]
        );
    }

    #[test]
    fn groups_without_sprites_are_drawn_in_their_order() {
        let sprites = build_among(
            &[],
            &[
                run(f32::NEG_INFINITY, 3, Blend::Alpha, 0..1),
                run(f32::NAN, 4, Blend::Alpha, 1..2),
            ],
        );
        assert_eq!(
            sprites.transparent(),
            [
                particle_draw(3, Blend::Alpha, 0..1),
                particle_draw(4, Blend::Alpha, 1..2),
            ]
        );
        assert_eq!(sprites.instances(), []);
        assert_eq!(sprites.opaque(), []);
    }

    #[test]
    fn a_sprite_to_draw_stays_small() {
        // Its instance, 40 bytes, its four textures, its entity, its depth and its orientation.
        assert_eq!(size_of::<DrawItem>(), 72);
    }

    #[test]
    fn instance_matches_the_layout_of_the_shader() {
        assert_eq!(size_of::<SpriteInstance>(), 40);
    }
}
