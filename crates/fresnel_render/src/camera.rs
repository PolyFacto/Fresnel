//! The camera: which part of the world is shown.

use fresnel_ecs::Component;
use fresnel_math::WorldPos;

/// The camera of the game: the world position shown at the centre of the screen.
///
/// A game spawns one entity with a camera and moves it, for example to follow the player. The
/// position is what is drawn: like the [`Sprite`](crate::Sprite), the camera is part of the
/// presentation, written once per frame, and snapshots leave it out.
///
/// When the world holds several cameras, the renderer draws through one of them and logs a
/// warning. Without a camera, it draws only the background.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Camera {
    /// The world position shown at the centre of the screen.
    pub position: WorldPos,
}

impl Component for Camera {}

impl Camera {
    /// A camera that shows `position` at the centre of the screen.
    #[must_use]
    pub fn new(position: WorldPos) -> Self {
        Self { position }
    }
}
