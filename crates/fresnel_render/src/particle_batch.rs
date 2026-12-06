//! Particle batches: the particles of a frame, laid out for the transparency pass, group by
//! group, from the back to the front.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use fresnel_math::{IsoProjection, Vec2, WorldPos};

use crate::batch::instance_index;
use crate::view::size_to_vec2;
use crate::visible::ScreenRect;
use crate::{Blend, Particle, ParticleGroup, Particles, Region};

/// The most particles a frame draws, about two million: those after them, from the back to the
/// front, are not drawn. 112 MiB of instances, below the 256 MiB of a buffer every GPU accepts.
pub const MAX_PARTICLES: usize = 1 << 21;

/// A particle as the shader reads it from the instance buffer: an image facing the camera,
/// centred on a point of the screen.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct ParticleInstance {
    /// The screen position of the centre of the image, in reference pixels.
    pub(crate) centre: [f32; 2],
    /// Half the width and half the height of the image on the screen, in reference pixels,
    /// before it is turned.
    pub(crate) half_size: [f32; 2],
    /// The depth of every pixel of the particle, which grows towards the camera, in tiles from
    /// the depth of the camera; then how far the image is turned clockwise on the screen, in
    /// radians.
    pub(crate) depth_rotation: [f32; 2],
    /// The colour the image is multiplied by, in linear values, then the opacity.
    pub(crate) color: [f32; 4],
    /// The part of the image drawn, in texture coordinates: its top left corner, then its bottom
    /// right corner.
    pub(crate) uv: [f32; 4],
}

/// What the particles of a group share once the size of its image is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GroupShape {
    /// Half the width and half the height of the image of a particle of size `1.0`: the larger
    /// side is `0.5`, the other one follows the aspect of the image or of its region.
    half_size_per_size: Vec2,
    /// The distance from the centre of a particle of size `1.0` to its corners, whatever its
    /// rotation: what the culling compares with the screen.
    radius_per_size: f32,
    /// The part of the image drawn, in texture coordinates.
    uv: [f32; 4],
}

impl GroupShape {
    /// The shape of the particles that draw `region` of an image of `image_size` pixels, or the
    /// whole image without a region.
    ///
    /// Returns `None` when the region does not fit in the image (see [`Region::fits`]).
    pub(crate) fn new(region: Option<Region>, image_size: (u32, u32)) -> Option<Self> {
        let image_size_px = size_to_vec2(image_size);
        let (region_origin, region_size) = match region {
            None => (Vec2::ZERO, image_size_px),
            Some(region) if region.fits(image_size) => (
                size_to_vec2((region.x, region.y)),
                size_to_vec2((region.width, region.height)),
            ),
            Some(_) => return None,
        };
        let half_size_per_size = region_size / region_size.max_element() / 2.0;
        let uv_min = region_origin / image_size_px;
        let uv_max = (region_origin + region_size) / image_size_px;
        Some(Self {
            half_size_per_size,
            radius_per_size: half_size_per_size.length(),
            uv: [uv_min.x, uv_min.y, uv_max.x, uv_max.y],
        })
    }
}

/// What a particle is drawn with, besides the particle itself.
#[derive(Clone, Copy, Debug)]
struct Layout<'a> {
    projection: &'a IsoProjection,
    /// The world position of the camera, which the depths are measured from.
    camera: WorldPos,
    /// The rectangle of the screen shown: the particles out of it are left out.
    shown: &'a ScreenRect,
    shape: GroupShape,
}

impl Layout<'_> {
    /// The instance of `particle`, or `None` if it is not drawn: its size is not a finite
    /// number greater than zero, its position is not finite, or its image is out of the screen.
    fn instance(&self, particle: &Particle) -> Option<ParticleInstance> {
        if !(particle.size > 0.0 && particle.size.is_finite()) {
            return None;
        }
        let centre = self.projection.to_screen(particle.position).0;
        let radius = Vec2::splat(particle.size * self.shape.radius_per_size);
        // A centre that is not finite fails the comparisons: the particle is left out.
        if !self.shown.overlaps_box(centre - radius, centre + radius) {
            return None;
        }
        let half_size = self.shape.half_size_per_size * particle.size;
        let depth = self
            .projection
            .depth(WorldPos(particle.position.0 - self.camera.0));
        Some(ParticleInstance {
            centre: centre.to_array(),
            half_size: half_size.to_array(),
            depth_rotation: [depth, particle.rotation],
            color: particle.color,
            uv: self.shape.uv,
        })
    }
}

/// One draw call of particles: consecutive instances that share their image and their blending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParticleBatch {
    /// The index of the handle of the image.
    pub(crate) image: u32,
    /// How the pixels are blended over what is behind them.
    pub(crate) blend: Blend,
    /// The instances drawn, in the instance buffer of the particles.
    pub(crate) instances: Range<u32>,
}

/// A group of particles drawn this frame: its place among the sprites, and its instances.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ParticleRun {
    /// The depth of the position of the group, which sorts it among the sprites.
    pub(crate) depth: f32,
    /// What it is drawn with, and its instances.
    pub(crate) batch: ParticleBatch,
}

/// A group of the frame, before its particles are laid out.
#[derive(Clone, Copy, Debug)]
struct GroupOrder {
    /// The depth of the position of the group.
    depth: f32,
    /// The index of the group in [`Particles`].
    index: usize,
}

/// The particles of a frame, laid out group by group, from the back to the front.
///
/// The groups are sorted by the depth of their position, those of equal depth in the order they
/// were pushed. The particles of a group keep their order: the simulation lists the particles of
/// an [`Blend::Alpha`] group from the back to the front. The instances of the groups follow each
/// other in that order, so that consecutive groups that share their image and their blending
/// are drawn by one draw call, when no sprite is drawn between them.
///
/// Its vectors are cleared and reused from frame to frame, so that a frame allocates only when
/// it draws more particles than any frame before.
#[derive(Debug, Default)]
pub(crate) struct ParticleBatches {
    order: Vec<GroupOrder>,
    runs: Vec<ParticleRun>,
    instances: Vec<ParticleInstance>,
    /// Whether the frame holds more particles in view than [`MAX_PARTICLES`].
    overflowed: bool,
}

impl ParticleBatches {
    /// Forgets the particles of the previous frame.
    pub(crate) fn clear(&mut self) {
        self.order.clear();
        self.runs.clear();
        self.instances.clear();
        self.overflowed = false;
    }

    /// Whether the last frame laid out held more particles in view than [`MAX_PARTICLES`], the
    /// last of which were left out.
    pub(crate) fn overflowed(&self) -> bool {
        self.overflowed
    }

    /// Lays out the particles of `particles` that cover part of `shown`, seen by a camera at
    /// `camera`, group by group, from the back to the front.
    ///
    /// `shape_of` gives the index of the handle of the image of a group and the shape of its
    /// particles, or `None` when the group is not drawn, such as when its image is not loaded.
    /// It is called once per group. A group none of whose particles is drawn is left out, and so
    /// are the particles after the first [`MAX_PARTICLES`] in view.
    pub(crate) fn build(
        &mut self,
        particles: &Particles,
        projection: &IsoProjection,
        camera: WorldPos,
        shown: &ScreenRect,
        mut shape_of: impl FnMut(&ParticleGroup) -> Option<(u32, GroupShape)>,
    ) {
        self.clear();
        self.order.extend(
            particles
                .groups()
                .enumerate()
                .map(|(index, (group, _))| GroupOrder {
                    depth: projection.depth(group.position),
                    index,
                }),
        );
        self.order
            .sort_unstable_by(|a, b| a.depth.total_cmp(&b.depth).then(a.index.cmp(&b.index)));
        for order in &self.order {
            let (group, list) = particles.group(order.index);
            let Some((image, shape)) = shape_of(group) else {
                continue;
            };
            let layout = Layout {
                projection,
                camera,
                shown,
                shape,
            };
            let start = self.instances.len();
            let mut drawn = list.iter().filter_map(|particle| layout.instance(particle));
            self.instances
                .extend(drawn.by_ref().take(MAX_PARTICLES - start));
            self.overflowed |= drawn.next().is_some();
            if self.instances.len() > start {
                self.runs.push(ParticleRun {
                    depth: order.depth,
                    batch: ParticleBatch {
                        image,
                        blend: group.blend,
                        instances: instance_index(start)..instance_index(self.instances.len()),
                    },
                });
            }
        }
    }

    /// The groups drawn, from the back to the front.
    pub(crate) fn runs(&self) -> &[ParticleRun] {
        &self.runs
    }

    /// The instances of the particles drawn, group by group, from the back to the front.
    pub(crate) fn instances(&self) -> &[ParticleInstance] {
        &self.instances
    }
}

#[cfg(test)]
mod tests {
    use fresnel_assets::{Handle, Image};

    use super::*;
    use crate::test_support::image_handle;

    /// Tiles of 16×8 pixels: `+x` moves a position by (8, 4) pixels, `+y` by (-8, 4), `+z` by
    /// (0, -8).
    fn projection() -> IsoProjection {
        IsoProjection::new(Vec2::new(16.0, 8.0), 8.0)
    }

    /// A screen of 64×32 reference pixels centred on the origin.
    fn shown() -> ScreenRect {
        ScreenRect {
            min: Vec2::new(-32.0, -16.0),
            max: Vec2::new(32.0, 16.0),
        }
    }

    fn group(image: Handle<Image>, blend: Blend, position: WorldPos) -> ParticleGroup {
        ParticleGroup {
            image,
            region: None,
            blend,
            position,
        }
    }

    fn particle(position: WorldPos, size: f32) -> Particle {
        Particle {
            position,
            size,
            rotation: 0.0,
            color: [1.0; 4],
        }
    }

    /// Builds the batches of `particles` through a camera at the origin, every group drawing a
    /// whole square image whose index is `10 * x + y` of its position.
    fn build(particles: &Particles) -> ParticleBatches {
        let mut batches = ParticleBatches::default();
        let shape = GroupShape::new(None, (4, 4)).unwrap();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the tests name the images by small whole numbers"
        )]
        let image_of = |group: &ParticleGroup| {
            let [x, y, _] = group.position.0.to_array();
            (10.0 * x + y) as u32
        };
        batches.build(
            particles,
            &projection(),
            WorldPos::ZERO,
            &shown(),
            |group| Some((image_of(group), shape)),
        );
        batches
    }

    #[test]
    fn particle_is_centred_on_its_position_with_the_aspect_of_its_region() {
        let shape = GroupShape::new(Some(Region::new(4, 2, 8, 2)), (16, 8)).unwrap();
        let layout = Layout {
            projection: &projection(),
            camera: WorldPos::new(1.0, 0.0, 0.0),
            shown: &shown(),
            shape,
        };
        let mut moving = particle(WorldPos::new(1.0, 0.0, 1.0), 12.0);
        moving.rotation = 0.5;
        moving.color = [2.0, 1.0, 0.5, 0.25];
        let instance = layout.instance(&moving).unwrap();
        assert_eq!(instance.centre, [8.0, -4.0]);
        // The region is 4 times wider than high: the larger side is the size.
        assert_eq!(instance.half_size, [6.0, 1.5]);
        // One unit above the camera.
        let up = projection().depth(WorldPos::new(0.0, 0.0, 1.0));
        assert_eq!(instance.depth_rotation, [up, 0.5]);
        assert_eq!(instance.color, [2.0, 1.0, 0.5, 0.25]);
        assert_eq!(instance.uv, [0.25, 0.25, 0.75, 0.5]);
    }

    #[test]
    fn taller_image_takes_the_size_along_its_height() {
        let shape = GroupShape::new(None, (2, 8)).unwrap();
        assert_eq!(shape.half_size_per_size, Vec2::new(0.125, 0.5));
        assert_eq!(shape.uv, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn region_out_of_the_image_gives_no_shape() {
        assert_eq!(GroupShape::new(Some(Region::new(4, 0, 8, 2)), (8, 8)), None);
        assert_eq!(GroupShape::new(Some(Region::new(0, 0, 0, 2)), (8, 8)), None);
    }

    #[test]
    fn particle_of_no_size_or_not_finite_is_not_drawn() {
        let layout = Layout {
            projection: &projection(),
            camera: WorldPos::ZERO,
            shown: &shown(),
            shape: GroupShape::new(None, (4, 4)).unwrap(),
        };
        for size in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(layout.instance(&particle(WorldPos::ZERO, size)), None);
        }
        for position in [
            WorldPos::new(f32::NAN, 0.0, 0.0),
            WorldPos::new(0.0, f32::INFINITY, 0.0),
            WorldPos::new(0.0, 0.0, f32::NEG_INFINITY),
        ] {
            assert_eq!(layout.instance(&particle(position, 4.0)), None);
        }
        assert!(layout.instance(&particle(WorldPos::ZERO, 4.0)).is_some());
    }

    #[test]
    fn particle_out_of_the_screen_is_not_drawn_whatever_its_rotation() {
        let layout = Layout {
            projection: &projection(),
            camera: WorldPos::ZERO,
            shown: &shown(),
            shape: GroupShape::new(None, (4, 4)).unwrap(),
        };
        // Four tiles along `x` and `y` project to (0, 32), 16 pixels below the screen.
        let below = WorldPos::new(4.0, 4.0, 0.0);
        assert_eq!(layout.instance(&particle(below, 22.0)), None);
        // Its corners reach 23 / sqrt(2) pixels from its centre, more than 16: turned by a
        // half a right angle, it covers the bottom of the screen.
        assert!(layout.instance(&particle(below, 23.0)).is_some());
        // Above the screen.
        let above = WorldPos::new(0.0, 0.0, 4.0);
        assert_eq!(layout.instance(&particle(above, 22.0)), None);
        assert!(layout.instance(&particle(above, 23.0)).is_some());
    }

    #[test]
    fn groups_are_sorted_by_depth_then_in_their_order() {
        let image = image_handle();
        let mut particles = Particles::new();
        // Named by their image: 30 and 3 at the same depth, 22 in front of them, 0 behind.
        let positions = [
            WorldPos::new(3.0, 0.0, 0.0),
            WorldPos::new(2.0, 2.0, 0.0),
            WorldPos::new(0.0, 3.0, 0.0),
            WorldPos::new(0.0, 0.0, 0.0),
        ];
        for position in positions {
            let list = particles.push_group(group(image, Blend::Additive, position), 2);
            list.fill(particle(WorldPos::ZERO, 1.0));
        }
        let batches = build(&particles);
        let images: Vec<u32> = batches.runs().iter().map(|run| run.batch.image).collect();
        assert_eq!(images, [0, 30, 3, 22]);
        let ranges: Vec<_> = batches
            .runs()
            .iter()
            .map(|run| run.batch.instances.clone())
            .collect();
        assert_eq!(ranges, [0..2, 2..4, 4..6, 6..8]);
        assert_eq!(batches.instances().len(), 8);
    }

    #[test]
    fn particles_of_a_group_keep_their_order() {
        let mut particles = Particles::new();
        let list = particles.push_group(group(image_handle(), Blend::Alpha, WorldPos::ZERO), 3);
        for (particle, size) in list.iter_mut().zip([3.0, 1.0, 2.0]) {
            *particle = self::particle(WorldPos::ZERO, size);
        }
        let batches = build(&particles);
        let sizes: Vec<f32> = batches
            .instances()
            .iter()
            .map(|instance| instance.half_size[0] * 2.0)
            .collect();
        assert_eq!(sizes, [3.0, 1.0, 2.0]);
    }

    #[test]
    fn group_not_drawn_or_out_of_the_screen_is_left_out() {
        let image = image_handle();
        let mut particles = Particles::new();
        // Its image is not drawn.
        particles
            .push_group(group(image, Blend::Alpha, WorldPos::new(1.0, 0.0, 0.0)), 1)
            .fill(particle(WorldPos::ZERO, 1.0));
        // Its particle is out of the screen.
        particles
            .push_group(group(image, Blend::Alpha, WorldPos::new(2.0, 0.0, 0.0)), 1)
            .fill(particle(WorldPos::new(100.0, 0.0, 0.0), 1.0));
        // It has no particle.
        particles.push_group(group(image, Blend::Alpha, WorldPos::new(3.0, 0.0, 0.0)), 0);
        let mut batches = ParticleBatches::default();
        let shape = GroupShape::new(None, (4, 4)).unwrap();
        let mut asked = 0;
        batches.build(
            &particles,
            &projection(),
            WorldPos::ZERO,
            &shown(),
            |group| {
                asked += 1;
                (group.position.0.x > 1.5).then_some((1, shape))
            },
        );
        assert_eq!(asked, 3);
        assert_eq!(batches.runs(), []);
        assert_eq!(batches.instances(), []);
    }

    #[test]
    fn particles_beyond_the_most_a_frame_draws_are_left_out() {
        let mut particles = Particles::new();
        // The back group fills the frame but one particle; the front one gets that one only.
        particles
            .push_group(
                group(image_handle(), Blend::Additive, WorldPos::ZERO),
                MAX_PARTICLES - 1,
            )
            .fill(particle(WorldPos::ZERO, 1.0));
        let front = WorldPos::new(0.5, 0.5, 0.0);
        particles
            .push_group(group(image_handle(), Blend::Additive, front), 3)
            .fill(particle(front, 1.0));
        let mut batches = build(&particles);
        assert_eq!(batches.instances().len(), MAX_PARTICLES);
        assert!(batches.overflowed());
        // The next frame forgets it.
        particles.clear();
        batches.build(&particles, &projection(), WorldPos::ZERO, &shown(), |_| {
            None
        });
        assert!(!batches.overflowed());
    }

    #[test]
    fn build_forgets_the_previous_frame() {
        let mut particles = Particles::new();
        particles
            .push_group(group(image_handle(), Blend::Alpha, WorldPos::ZERO), 2)
            .fill(particle(WorldPos::ZERO, 1.0));
        let mut batches = build(&particles);
        particles.clear();
        batches.build(&particles, &projection(), WorldPos::ZERO, &shown(), |_| {
            None
        });
        assert_eq!(batches.runs(), []);
        assert_eq!(batches.instances(), []);
    }

    #[test]
    fn instance_matches_the_layout_of_the_shader() {
        assert_eq!(size_of::<ParticleInstance>(), 56);
    }
}
