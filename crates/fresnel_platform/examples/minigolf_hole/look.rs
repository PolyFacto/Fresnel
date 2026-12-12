//! The look of the hole in the dark, shared by the demo and the engine's editor, which shows it as the game does.

use fresnel_ecs::World;
use fresnel_render::{ClearColor, Color, Exposure};

/// Exposure of the dark: the ball's and the torches' light, a few dozen lumens, read well.
const EV100: f32 = 0.0;
/// What shows where nothing is drawn: almost black, a little blue.
const BACKGROUND: Color = Color::new(0.002, 0.002, 0.004);

/// Gives `world` the hole's exposure and background.
pub fn insert(world: &mut World) {
    world.insert_resource(Exposure { ev100: EV100 });
    world.insert_resource(ClearColor(BACKGROUND));
}
