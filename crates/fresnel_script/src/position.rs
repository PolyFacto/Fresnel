//! `Position`, the engine's place of entities, as scripts see it.

use fresnel_app::Position;

use crate::component::{ComponentDescription, ScriptComponent};

/// `Position[ball]` is where the entity stands, a `vector` in meters; writing it moves the entity, drawn sliding
/// there between two ticks. `Position.teleport(ball, point)` moves it at once, drawn there without sliding.
impl ScriptComponent for Position {
    const NAME: &'static str = "Position";

    fn describe(description: &mut ComponentDescription<Self>) {
        description
            .value(
                |position| position.current,
                |position, point| position.current = point,
                Position::new,
            )
            .method("teleport", Position::teleport);
    }
}
