//! The collision of the static world drawn over its sprites (docs/architecture/physics.md): each triangle of each
//! [`StaticCollider`]'s mesh, where its entity stands and turned as it is ([`PlacedMesh::triangles`]), its edges in
//! its surface's color ([`Color::of_name`], as the editor draws them). C shows or hides it. The lines are drawn
//! over everything: hidden edges show through.

use fresnel_app::{Position, Turn};
use fresnel_assets::{Assets, CollisionMesh};
use fresnel_core::info;
use fresnel_ecs::{Query, Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_physics::{PlacedMesh, StaticCollider};
use fresnel_render::{Color, DebugLines};

const SWITCH_COLLISION: ButtonAction = ButtonAction::new("demo.switch_collision");

/// Whether the collision is drawn.
pub struct CollisionView {
    is_shown: bool,
}

impl Resource for CollisionView {}

/// Binds C, by its place on the keyboard: the same key on QWERTY and AZERTY keyboards.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(SWITCH_COLLISION, ButtonInput::Key(KeyCode::KeyC));
}

/// Adds what the view needs to `world`, the collision shown.
pub fn insert(world: &mut World) {
    world.insert_resource(CollisionView { is_shown: true });
    world.insert_resource(DebugLines::new());
    info!("collision drawn over the sprites, colored by surface; C hides or shows it");
}

/// Applies C, then draws the collision of every static collider whose mesh is loaded, again each frame: the
/// meshes reload when their file changes (presentation).
pub fn draw(
    actions: Res<Actions>,
    mut view: ResMut<CollisionView>,
    colliders: Query<(&StaticCollider, &Position, Option<&Turn>)>,
    meshes: Res<Assets<CollisionMesh>>,
    mut lines: ResMut<DebugLines>,
) {
    if actions.just_pressed(SWITCH_COLLISION) {
        view.is_shown = !view.is_shown;
    }
    lines.clear();
    if !view.is_shown {
        return;
    }
    for (collider, position, turn) in colliders.iter() {
        let Some(mesh) = meshes.get(collider.mesh) else {
            continue;
        };
        let placed = PlacedMesh {
            mesh,
            position: position.current,
            turn: turn.copied().unwrap_or_default(),
        };
        for (corners, surface) in placed.triangles() {
            let color = Color::of_name(surface);
            for (index, corner) in corners.iter().enumerate() {
                lines.push(*corner, corners[(index + 1) % corners.len()], color);
            }
        }
    }
}
