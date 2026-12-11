//! The collision of the static world drawn over its sprites (docs/architecture/physics.md): each triangle of each
//! [`StaticCollider`]'s mesh, where its entity stands and turned as it is, its edges colored by its surface. C shows
//! or hides it. The lines are drawn over everything: hidden edges show through.

use fresnel_app::{Position, Turn};
use fresnel_assets::{Assets, CollisionMesh};
use fresnel_core::info;
use fresnel_ecs::{Query, Res, ResMut, Resource, World};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_physics::StaticCollider;
use fresnel_render::{Color, DebugLines};

const SWITCH_COLLISION: ButtonAction = ButtonAction::new("demo.switch_collision");

/// The color of each surface the demos know, by name; any other surface is drawn in [`UNKNOWN_SURFACE`].
const SURFACE_COLORS: [(&str, Color); 3] = [
    ("felt", Color::new(0.2, 1.0, 0.3)),
    ("wood", Color::new(1.0, 0.55, 0.1)),
    ("stone", Color::new(0.7, 0.75, 0.85)),
];
const UNKNOWN_SURFACE: Color = Color::new(1.0, 0.0, 1.0);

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
        let turn = turn.copied().unwrap_or_default();
        for triangle in mesh.triangles() {
            let corners = mesh
                .corners(triangle)
                .map(|corner| position.current + turn.apply(corner));
            let color = surface_color(mesh.surface(triangle));
            for (index, corner) in corners.iter().enumerate() {
                lines.push(*corner, corners[(index + 1) % corners.len()], color);
            }
        }
    }
}

/// The color the demo draws the surface `name` in.
pub fn surface_color(name: &str) -> Color {
    SURFACE_COLORS
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(UNKNOWN_SURFACE, |(_, color)| *color)
}
