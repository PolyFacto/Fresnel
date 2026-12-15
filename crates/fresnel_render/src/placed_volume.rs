//! The volumes carrying something the GPU blends at each point of the world (ADR 0080): the fog (`fog.rs`), the
//! ambient light (`ambient_light.rs`). The presentation gathers them each frame, where the frame draws them, in the
//! order they apply; the renderer copies those the camera may show to the GPU (`gpu_volumes.rs`).

use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, Resource};
use fresnel_volumes::Volume;
#[cfg(test)]
use fresnel_volumes::VolumeEffect;

use crate::camera::CameraView;

/// A volume carrying a `T`, where the frame draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlacedVolume<T> {
    pub(crate) entity: Entity,
    pub(crate) volume: Volume,
    /// What it carries.
    pub(crate) carried: T,
    /// Its interpolated position; `None` for a global volume without one.
    pub(crate) position: Option<Vec3>,
}

impl<T> PlacedVolume<T> {
    /// Whether some of it may show through `camera`: a global volume always, a shaped one without a position never.
    pub(crate) fn may_show(&self, camera: &CameraView) -> bool {
        let reach = self.volume.shape.bounding_radius() + self.volume.margin_m.max(0.0);
        reach.is_infinite()
            || self
                .position
                .is_some_and(|position| camera.may_show_sphere(position, reach))
    }
}

/// Every volume carrying a `T` the frame draws, in the order they apply (by priority, the lowest first, then by
/// entity), a resource the presentation fills each frame, its storage reused.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlacedVolumes<T> {
    volumes: Vec<PlacedVolume<T>>,
}

impl<T> Default for PlacedVolumes<T> {
    fn default() -> Self {
        Self {
            volumes: Vec::new(),
        }
    }
}

impl<T: Send + Sync + 'static> Resource for PlacedVolumes<T> {}

impl<T> PlacedVolumes<T> {
    /// Replaces the volumes with `volumes`, put in the order they apply. Allocates nothing once its storage holds as
    /// many.
    pub(crate) fn gather(&mut self, volumes: impl IntoIterator<Item = PlacedVolume<T>>) {
        self.gather_over(None, volumes);
    }

    /// Replaces the volumes with `base`, applying before every other whatever their priorities, then `volumes`, put
    /// in the order they apply. Allocates nothing once its storage holds as many.
    pub(crate) fn gather_over(
        &mut self,
        base: Option<PlacedVolume<T>>,
        volumes: impl IntoIterator<Item = PlacedVolume<T>>,
    ) {
        self.volumes.clear();
        self.volumes.extend(base);
        let first = self.volumes.len();
        self.volumes.extend(volumes);
        self.volumes[first..]
            .sort_unstable_by_key(|placed| (placed.volume.priority, placed.entity));
    }

    /// The volumes, in the order they apply.
    pub(crate) fn as_slice(&self) -> &[PlacedVolume<T>] {
        &self.volumes
    }
}

#[cfg(test)]
impl<T: VolumeEffect> PlacedVolumes<T> {
    /// What the volumes blend to at `point`, as the GPU must blend them there: each volume weighing something at
    /// the point, in the order they apply, from the engine's defaults. What the shaders' checks compare with.
    pub(crate) fn blended_at(&self, point: Vec3) -> T::Blended {
        let mut blended = T::Blended::default();
        for placed in &self.volumes {
            let weight = placed.volume.weight(placed.position, point);
            if weight > 0.0 {
                placed.carried.blend_into(&mut blended, weight);
            }
        }
        blended
    }
}

#[cfg(test)]
mod tests {
    use fresnel_core::math::UVec2;
    use fresnel_ecs::World;
    use fresnel_volumes::VolumeShape;

    use super::*;
    use crate::camera::Camera;
    use crate::fog::{BlendedFog, Fog};

    /// A sphere of 1 m carrying `carried`, of `priority`, with a margin of 1 m, at `x` along the world's x axis.
    fn sphere(world: &mut World, x: f32, priority: i32, carried: Fog) -> PlacedVolume<Fog> {
        PlacedVolume {
            entity: world.spawn(()),
            volume: Volume {
                margin_m: 1.0,
                priority,
                ..Volume::new(VolumeShape::Sphere { radius_m: 1.0 })
            },
            carried,
            position: Some(Vec3::new(x, 0.0, 0.0)),
        }
    }

    #[test]
    fn a_volume_may_show_if_its_margin_reaches_the_view() {
        let entity = World::new().spawn(());
        let camera = Camera {
            target: Vec3::ZERO,
            ..Camera::default()
        }
        .view(UVec2::new(1280, 720));
        let volume = |x: f32, margin_m: f32| PlacedVolume {
            entity,
            volume: Volume {
                margin_m,
                ..Volume::new(VolumeShape::Sphere { radius_m: 1.0 })
            },
            carried: (),
            position: Some(Vec3::new(x, -x, 0.0)),
        };
        assert!(volume(0.0, 0.0).may_show(&camera));
        let far = 100.0;
        assert!(!volume(far, 0.0).may_show(&camera));
        assert!(volume(far, far * 2.0).may_show(&camera), "its margin");
        let global = PlacedVolume {
            volume: Volume::new(VolumeShape::Everywhere),
            position: None,
            ..volume(far, 0.0)
        };
        assert!(global.may_show(&camera));
        let lost = PlacedVolume {
            position: None,
            ..volume(0.0, 0.0)
        };
        assert!(!lost.may_show(&camera), "a shape needs a place");
    }

    #[test]
    fn volumes_blend_at_a_point_in_the_order_they_apply() {
        let mut world = World::new();
        let density = |density| Fog {
            density: Some(density),
            ..Fog::default()
        };
        let mut volumes = PlacedVolumes::default();
        // Gathered out of order: the higher priority applies last.
        volumes.gather([
            sphere(&mut world, 0.0, 2, density(0.8)),
            sphere(&mut world, 0.0, 1, density(0.2)),
        ]);
        assert_eq!(volumes.blended_at(Vec3::ZERO).density, 0.8);
        // Halfway across both margins, a smoothstep's half: 0.2 by half, then 0.8 by half.
        let halfway = volumes.blended_at(Vec3::new(1.5, 0.0, 0.0));
        assert!((halfway.density - 0.45).abs() < 1e-6, "{halfway:?}");
        assert_eq!(
            volumes.blended_at(Vec3::new(5.0, 0.0, 0.0)),
            BlendedFog::DEFAULT
        );
    }
}
