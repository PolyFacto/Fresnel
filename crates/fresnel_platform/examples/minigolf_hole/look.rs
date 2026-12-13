//! The look of the hole in the dark that the scene leaves to code, shared by the demo and the engine's editor, which
//! shows it as the game does. The exposure is the scene's: its global volume (`course.scene.ron`).

use fresnel_ecs::World;
use fresnel_render::{ClearColor, Color};

/// What shows where nothing is drawn: almost black, a little blue.
const BACKGROUND: Color = Color::new(0.002, 0.002, 0.004);

/// Gives `world` the hole's background.
pub fn insert(world: &mut World) {
    world.insert_resource(ClearColor(BACKGROUND));
}
