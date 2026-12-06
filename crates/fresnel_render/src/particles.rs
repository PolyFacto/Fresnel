//! Particles: the many small sprites of the emitters of `fresnel_particles`, drawn among the
//! sprites without being entities of their own.

use std::ops::Range;

use fresnel_assets::{Handle, Image};
use fresnel_ecs::Resource;
use fresnel_math::WorldPos;
use serde::{Deserialize, Serialize};

use crate::Region;

/// How the pixels of a group of particles are blended over what is behind them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Blend {
    /// Blended by their opacity, as the semi-transparent pixels of the sprites, such as smoke or
    /// dust: a particle hides what is behind it as much as it is opaque. The particles of a
    /// group are drawn in their order, so the group lists them from the back to the front. The
    /// default.
    #[default]
    Alpha,
    /// Added to what is behind them, weighed by their opacity, such as sparks, fire or magic: the
    /// more particles overlap, the brighter, whatever their order.
    Additive,
}

/// What the particles of a group share: their image, how they are blended, and where the group
/// stands among the sprites.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleGroup {
    /// The image each particle draws.
    pub image: Handle<Image>,
    /// The part of the image drawn: `None`, the whole image; or `Some(Region)`, a rectangle of
    /// it.
    pub region: Option<Region>,
    /// How the pixels of the particles are blended over what is behind them.
    pub blend: Blend,
    /// The world position that sorts the group among the semi-transparent pixels of the sprites,
    /// from the back to the front, such as the position of its emitter.
    pub position: WorldPos,
}

/// One particle: a small image facing the camera, centred on a world position.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Particle {
    /// The world position of the centre of the particle.
    pub position: WorldPos,
    /// The size of the larger side of its image on the screen, in reference pixels. A particle
    /// of size `0.0` is not drawn.
    pub size: f32,
    /// How far the image is turned clockwise on the screen around its centre, in radians.
    pub rotation: f32,
    /// The colour the image is multiplied by, in linear values, followed by the opacity it is
    /// multiplied by. The colour can go above `1.0`, to make a particle brighter than its image,
    /// such as a spark: the frame is drawn in HDR. The opacity is kept between `0.0` and `1.0`.
    pub color: [f32; 4],
}

/// A group and where its particles are in [`Particles`].
#[derive(Clone, Debug)]
struct GroupEntry {
    group: ParticleGroup,
    particles: Range<usize>,
}

/// The particles drawn in the next frame, by group: a resource of the world, which the renderer
/// reads when the world holds it.
///
/// The emitters of `fresnel_particles` fill it each frame. The particles of all the groups are
/// stored in one contiguous array, which [`push_group`](Self::push_group) grows and
/// [`groups_mut`](Self::groups_mut) splits into one slice per group, so that each group can be
/// written by its own job.
///
/// Its vectors are cleared and reused from frame to frame, so that a frame allocates only when it
/// holds more particles than any frame before.
#[derive(Debug, Default)]
pub struct Particles {
    groups: Vec<GroupEntry>,
    particles: Vec<Particle>,
}

impl Resource for Particles {}

impl Particles {
    /// No particle.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets every group and its particles.
    pub fn clear(&mut self) {
        self.groups.clear();
        self.particles.clear();
    }

    /// Adds a group of `count` particles, each of size `0.0` until it is written, and returns
    /// them to write.
    pub fn push_group(&mut self, group: ParticleGroup, count: usize) -> &mut [Particle] {
        let start = self.particles.len();
        self.particles.resize(start + count, Particle::default());
        self.groups.push(GroupEntry {
            group,
            particles: start..start + count,
        });
        &mut self.particles[start..]
    }

    /// The number of groups.
    #[must_use]
    pub fn group_count(&self) -> usize {
        self.groups.len()
    }

    /// The number of particles, of every group.
    #[must_use]
    pub fn len(&self) -> usize {
        self.particles.len()
    }

    /// Whether it holds no particle.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    /// Each group, in the order they were pushed, with its particles.
    pub fn groups(&self) -> impl ExactSizeIterator<Item = (&ParticleGroup, &[Particle])> {
        self.groups
            .iter()
            .map(|entry| (&entry.group, &self.particles[entry.particles.clone()]))
    }

    /// The group pushed at `index`, with its particles, as the renderer reads the groups in the
    /// order it draws them.
    pub(crate) fn group(&self, index: usize) -> (&ParticleGroup, &[Particle]) {
        let entry = &self.groups[index];
        (&entry.group, &self.particles[entry.particles.clone()])
    }

    /// Each group, in the order they were pushed, with its particles to write: the slices are
    /// disjoint, so each can be written by its own job.
    pub fn groups_mut(
        &mut self,
    ) -> impl ExactSizeIterator<Item = (&ParticleGroup, &mut [Particle])> {
        let mut rest = self.particles.as_mut_slice();
        self.groups.iter().map(move |entry| {
            let (particles, after) = std::mem::take(&mut rest).split_at_mut(entry.particles.len());
            rest = after;
            (&entry.group, particles)
        })
    }
}
