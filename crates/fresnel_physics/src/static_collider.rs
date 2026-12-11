//! Pieces of the static world: entities whose model's collision, exported from Blender, stands where they are
//! placed (ADR 0056).

use fresnel_app::{Position, Turn};
use fresnel_assets::{
    CollisionMesh, Handle, SaveProblem, SceneComponent, SceneLoadContext, SceneRegistry,
    SceneSaveContext, VirtualPath,
};
use fresnel_ecs::Component;

/// The collision of a piece of the static world (a piece of a course, a wall): its model's [`CollisionMesh`],
/// loaded into the [`Assets<CollisionMesh>`](fresnel_assets::Assets) resource, placed at the entity's `Position`
/// and turned by its `Turn` if it has one (`fresnel_app`).
///
/// Written in scene files as the path of the mesh's file, next to the piece's sprite:
/// `StaticCollider: "sprites/straight/collision.fcol"`. Place a piece with its `Turn`, even 0: without one, its
/// sprite shows its heading (0 faces +Y, the model's back) while its collision stays as modeled (ADR 0057).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaticCollider {
    /// The model's collision geometry.
    pub mesh: Handle<CollisionMesh>,
}

impl Component for StaticCollider {}

impl SceneComponent for StaticCollider {
    const NAME: &'static str = "StaticCollider";
    type Saved = VirtualPath;

    fn from_saved(saved: VirtualPath, context: &mut SceneLoadContext<'_>) -> Self {
        Self {
            mesh: context.load(&saved),
        }
    }

    fn to_saved(&self, context: &SceneSaveContext<'_>) -> Result<VirtualPath, SaveProblem> {
        context.path(self.mesh)
    }
}

/// Makes the components the physics reads known to scene files: [`StaticCollider`] and
/// [`Trigger`](crate::Trigger), and the `Position` and `Turn` that place them. A game simulating collisions calls it before its scenes spawn;
/// [`add_static_world`](crate::add_static_world) does.
pub fn register_scene_components(registry: &mut SceneRegistry) {
    registry
        .register::<StaticCollider>()
        .register::<crate::Trigger>()
        .register::<Position>()
        .register::<Turn>();
}
