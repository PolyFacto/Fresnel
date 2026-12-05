//! The camera: which part of the world is shown.

use fresnel_ecs::{Component, SerialiseMode};
use fresnel_math::WorldPos;
use serde::{Deserialize, Serialize};

/// The camera of the game: the world position shown at the centre of the screen.
///
/// A game spawns one entity with a camera and moves it, for example to follow the player. The
/// position is what is drawn: like the [`Sprite`](crate::Sprite), the camera is part of the
/// presentation, written once per frame, and snapshots leave it out.
///
/// When the world holds several cameras, the renderer draws through one of them and logs a
/// warning. Without a camera, it draws only the background.
///
/// The formats of the ECS hold it under the name `camera`: `"camera": (position: (8.0, 8.0, 0.0))`
/// in a scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// The world position shown at the centre of the screen.
    pub position: WorldPos,
}

impl Component for Camera {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("camera");
}

impl Camera {
    /// A camera that shows `position` at the centre of the screen.
    #[must_use]
    pub fn new(position: WorldPos) -> Self {
        Self { position }
    }
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::{TypeRegistry, World};

    use super::*;

    #[test]
    fn cameras_go_through_the_text_format() {
        let camera = Camera::new(WorldPos::new(8.0, -2.5, 1.0));
        let mut world = World::new();
        world.spawn(camera);

        let text = world.to_text().unwrap();
        assert!(text.contains(r#""camera": ("#), "{text}");
        let mut types = TypeRegistry::new();
        types.register_component::<Camera>();
        let mut copy = World::new();
        copy.read_text(&text, &types).unwrap();
        let cameras: Vec<Camera> = copy.query::<&Camera>().copied().collect();
        assert_eq!(cameras, [camera]);
    }
}
