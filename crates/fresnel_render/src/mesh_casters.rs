//! The meshes casting the frame's shadows (ADR 0061): every animated sprite whose model has a shadow mesh, that mesh
//! placed at the sprite's position and turned as the direction it is seen from shows the model, all baked into one
//! list of world-space triangles, which the shadow maps draw (`shadow_maps.rs`).

use fresnel_app::{FrameTime, Position, Turn};
use fresnel_assets::{Assets, ShadowMesh};
use fresnel_core::math::Vec3;
use fresnel_core::profile_scope;
use fresnel_ecs::{Query, Res, ResMut, Resource};

use crate::animated_sprite::AnimatedSprite;
use crate::sprite_sheet::{ShadowCaster, SpriteSheets};

/// A sprite's shadow mesh as the last bake saw it: what, when it changes, bakes the triangles again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PlacedCaster {
    caster: ShadowCaster,
    /// Where the sprite's anchor stands, the model's origin, in meters.
    position: Vec3,
    /// Whether its mesh was loaded: one that is not is left out until it is.
    is_ready: bool,
}

/// The corners of the box holding every triangle of the [`MeshCasters`], in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bounds {
    pub(crate) min: Vec3,
    pub(crate) max: Vec3,
}

/// The triangles casting the frame's shadows through the shadow maps, in world space, a resource the presentation
/// keeps (system `render.mesh_casters`) and the renderer draws. Baked again only when a caster appears, moves,
/// turns, goes, or its mesh loads or reloads: the renderer draws its shadow maps again then, and only then for
/// still lights.
#[derive(Debug, Default)]
pub(crate) struct MeshCasters {
    /// The casters of the last bake, in the order of the query.
    placed: Vec<PlacedCaster>,
    /// The casters of this frame, gathered into this buffer, kept between frames.
    current: Vec<PlacedCaster>,
    /// How many entries of [`Assets::reloaded`] the last bake saw.
    reloads_seen: usize,
    /// Three corners per triangle, in meters.
    corners: Vec<Vec3>,
    /// The box holding them, `None` without triangles.
    bounds: Option<Bounds>,
    /// Counts the bakes: changes whenever the triangles do.
    version: u64,
}

impl Resource for MeshCasters {}

impl MeshCasters {
    /// The triangles casting shadows, three corners each, in meters in the world.
    pub(crate) fn corners(&self) -> &[Vec3] {
        &self.corners
    }

    /// The box holding every triangle; `None` without any.
    pub(crate) fn bounds(&self) -> Option<Bounds> {
        self.bounds
    }

    /// Changes whenever the triangles do.
    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    /// Bakes the triangles of `casters` again, their meshes in `meshes`, if they differ from the last bake's or a
    /// mesh reloaded since.
    fn update(
        &mut self,
        casters: impl Iterator<Item = (ShadowCaster, Vec3)>,
        meshes: &Assets<ShadowMesh>,
    ) {
        self.current.clear();
        self.current
            .extend(casters.map(|(caster, position)| PlacedCaster {
                caster,
                position,
                is_ready: meshes.get(caster.mesh).is_some(),
            }));
        let reloads = meshes.reloaded().len();
        if self.current == self.placed && reloads == self.reloads_seen {
            return;
        }
        profile_scope!("render.mesh_casters.bake");
        self.reloads_seen = reloads;
        std::mem::swap(&mut self.placed, &mut self.current);
        self.corners.clear();
        for placed in &self.placed {
            let Some(mesh) = meshes.get(placed.caster.mesh) else {
                continue;
            };
            let (sin, cos) = placed.caster.rotation.sin_cos();
            let place = |corner: Vec3| {
                Vec3::new(
                    corner.x * cos - corner.y * sin,
                    corner.x * sin + corner.y * cos,
                    corner.z,
                ) + placed.position
            };
            self.corners
                .extend(mesh.corners().flat_map(|triangle| triangle.map(place)));
        }
        self.bounds = self.corners.iter().fold(None, |bounds, &corner| {
            Some(bounds.map_or(
                Bounds {
                    min: corner,
                    max: corner,
                },
                |Bounds { min, max }| Bounds {
                    min: min.min(corner),
                    max: max.max(corner),
                },
            ))
        });
        self.version = self.version.wrapping_add(1);
    }
}

/// The presentation system `render.mesh_casters`: bakes the [`MeshCasters`] again when the animated sprites
/// casting their shadows through a mesh changed.
pub(crate) fn prepare_mesh_casters(
    sprites: Query<(&AnimatedSprite, &Position, Option<&Turn>)>,
    sheets: Res<SpriteSheets>,
    meshes: Res<Assets<ShadowMesh>>,
    time: Res<FrameTime>,
    mut casters: ResMut<MeshCasters>,
) {
    let interpolation = time.interpolation();
    casters.update(
        sprites.iter().filter_map(|(sprite, position, turn)| {
            Some((
                sheets.shadow_caster_of(sprite, turn)?,
                position.interpolated(interpolation),
            ))
        }),
        &meshes,
    );
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use fresnel_assets::Handle;

    use super::*;

    /// A triangle standing on the X axis, from the origin to 1 m along X, 1 m high.
    fn wall() -> ShadowMesh {
        ShadowMesh::new(
            vec![Vec3::ZERO, Vec3::X, Vec3::new(0.0, 0.0, 1.0)],
            vec![[0, 1, 2]],
        )
        .expect("the wall is valid")
    }

    fn caster(mesh: Handle<ShadowMesh>, rotation: f32) -> ShadowCaster {
        ShadowCaster { mesh, rotation }
    }

    #[test]
    fn meshes_are_placed_and_turned_and_baked_again_only_when_they_change() {
        let mut meshes = Assets::new();
        let mesh = meshes.add(wall());
        let mut casters = MeshCasters::default();
        let placed = [
            (caster(mesh, 0.0), Vec3::new(2.0, 0.0, 0.0)),
            (caster(mesh, FRAC_PI_2), Vec3::new(0.0, 3.0, 0.0)),
        ];
        casters.update(placed.into_iter(), &meshes);
        let corners = casters.corners();
        assert_eq!(corners.len(), 6);
        assert_eq!(corners[1], Vec3::new(3.0, 0.0, 0.0));
        // A quarter turn counterclockwise takes +X to +Y.
        assert!(corners[4].abs_diff_eq(Vec3::new(0.0, 4.0, 0.0), 1.0e-6));
        let bounds = casters.bounds().expect("triangles");
        assert!(bounds.min.abs_diff_eq(Vec3::ZERO, 1.0e-6));
        assert!(bounds.max.abs_diff_eq(Vec3::new(3.0, 4.0, 1.0), 1.0e-6));

        let version = casters.version();
        casters.update(placed.into_iter(), &meshes);
        assert_eq!(casters.version(), version, "nothing changed");
        casters.update(placed.into_iter().take(1), &meshes);
        assert_ne!(casters.version(), version, "a caster went");
        assert_eq!(casters.corners().len(), 3);
        casters.update(std::iter::empty(), &meshes);
        assert_eq!(casters.bounds(), None);
    }

    #[test]
    fn a_mesh_still_loading_casts_once_loaded() {
        let meshes = Assets::<ShadowMesh>::new();
        let mut casters = MeshCasters::default();
        // A handle no mesh stands behind yet.
        let loading = Handle::from_index(0);
        casters.update([(caster(loading, 0.0), Vec3::ZERO)].into_iter(), &meshes);
        assert!(casters.corners().is_empty());
    }
}
