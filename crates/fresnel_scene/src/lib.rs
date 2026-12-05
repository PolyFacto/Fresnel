//! Scenes of the Fresnel engine: sets of entities built by composition of components, loaded from
//! files through `fresnel_assets` and saved to them, in the text format of the ECS.
//!
//! A level is a scene. A scene file holds entities with their components, and the resources they
//! need, as [`World::to_text`](fresnel_ecs::World::to_text) writes them. A reusable group of
//! entities is a scene too, which an entity of another scene includes with an [`Include`]: the
//! group is spawned where that entity is, as many times as it is included.
//!
//! [`Scenes`] spawns the scenes into a world once their files are loaded, despawns them with every
//! entity they spawned, spawns them again when their files change, and saves the world as a
//! scene.

mod include;
mod scene;
mod scenes;

pub use crate::include::Include;
pub use crate::scene::{SCENE_EXTENSION, Scene, SceneFileError, SceneLoader};
pub use crate::scenes::{SceneError, SceneId, SceneState, Scenes};
