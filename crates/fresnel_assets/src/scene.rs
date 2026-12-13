//! Scenes: entities and their components, described in RON files that people, Claude and the editor all read
//! and write (ADR 0010, ADR 0040).
//!
//! A scene file names each entity by a number, stable for the file's whole life, and each component by its name
//! in the [`SceneRegistry`]. Assets are named by their virtual path:
//!
//! ```ron
//! (
//!     entities: {
//!         1: (
//!             Position: (2.0, 3.0, 0.0),
//!             Sprite: (
//!                 texture: "sprites/pillar.png",
//!                 size: (1.0, 3.0),
//!             ),
//!         ),
//!     },
//! )
//! ```
//!
//! Loading a [`Scene`] reads the file in the background and checks its structure; the [`SceneSpawner`] then turns
//! it into entities, all or nothing, and keeps them in step with the file when it reloads. [`save_scene`] writes
//! them back, always the same way, so that a file loaded and saved again is unchanged.

mod component;
mod defaults;
mod edit;
mod entity_values;
mod parse;
mod registry;
mod save;
mod spawner;
mod sync;
#[cfg(test)]
mod test_support;
mod value;

use std::fmt::{self, Display};
use std::sync::Arc;

pub use component::{
    SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext, saved_degrees,
};
pub use edit::{ComponentProblem, remove_component, set_component};
pub use entity_values::EntityValues;
pub use registry::SceneRegistry;
pub use save::save_scene;
pub use spawner::{
    SceneSpawner, despawn_scene, despawn_scene_entity, spawn_scene_entity, spawn_scenes,
};
pub use value::{BlankForm, Number, SceneValue, Shape, ValueStep};

use ron::extensions::Extensions;

use crate::Asset;
use crate::ron_syntax::TextPosition;

/// How scene files read and write their components' RON: an optional field holding a value is written as the value
/// alone, `exposure_ev100: 2.0` rather than `exposure_ev100: Some(2.0)`, and read either way.
fn component_ron_options() -> ron::Options {
    ron::Options::default().with_default_extension(Extensions::IMPLICIT_SOME)
}

/// A scene, loaded from its file (`*.scene.ron`): its entities, each with the components it holds, as the file
/// describes them.
///
/// It is an [`Asset`]: loading one reads the file and checks its structure (RON, each entity once, each component
/// once per entity), refusing it with a [`SceneProblem`]. Its components are read when the [`SceneSpawner`]
/// spawns it, through the [`SceneRegistry`].
#[derive(Clone, Debug)]
pub struct Scene {
    /// By number, in increasing order. Shared: spawning a scene reads it while the world changes.
    entities: Arc<[SceneEntity]>,
    /// The lowest number none of its entities ever had: the file's last entity's next, or more if the file says
    /// that later ones were removed (`next_entity`). A number is never given to another entity (ADR 0069).
    first_unused: u32,
}

/// The number of a scene's first entity.
const FIRST_NUMBER: u32 = 1;

/// An entity of a scene file.
#[derive(Debug)]
struct SceneEntity {
    /// Its number in the file, unique in it.
    id: u32,
    /// Its components, as the file writes them.
    components: Vec<ComponentSource>,
}

/// A component of an entity of a scene file, as written: read when the scene is spawned, by the component type
/// its name designates.
#[derive(Debug)]
struct ComponentSource {
    /// Its name in the [`SceneRegistry`].
    name: String,
    /// Its value, as RON text.
    ron: String,
    /// Where the value starts in the file.
    at: TextPosition,
}

impl Asset for Scene {
    type Error = SceneProblem;

    fn decode(bytes: &[u8]) -> Result<Self, SceneProblem> {
        parse::parse(bytes)
    }
}

/// Why a scene file cannot be loaded, or its entities spawned.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum SceneProblem {
    /// The text is not RON, is not a scene, or names an entity, or a component of an entity, twice.
    Syntax {
        /// Line of the problem, from 1.
        line: usize,
        /// Column of the problem, from 1.
        column: usize,
        /// What is wrong.
        message: String,
    },
    /// An entity holds a component the [`SceneRegistry`] does not know.
    UnknownComponent {
        /// The entity's number in the file.
        entity: u32,
        /// The component's name, as written.
        component: String,
        /// Line of the component's value, from 1.
        line: usize,
        /// Column of the component's value, from 1.
        column: usize,
        /// The names the registry knows, in order.
        known: Vec<&'static str>,
    },
    /// A component's value is not one of its type: a field it does not have, a value of the wrong type.
    InvalidComponent {
        /// The entity's number in the file.
        entity: u32,
        /// The component's name.
        component: String,
        /// Line of the problem, from 1.
        line: usize,
        /// Column of the problem, from 1.
        column: usize,
        /// What is wrong.
        message: String,
    },
}

impl Display for SceneProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax {
                line,
                column,
                message,
            } => write!(f, "line {line}, column {column}: {message}"),
            Self::UnknownComponent {
                entity,
                component,
                line,
                column,
                known,
            } => write!(
                f,
                "line {line}, column {column}: entity {entity}: no component is named `{component}` (scene \
                 components: {})",
                known.join(", ")
            ),
            Self::InvalidComponent {
                entity,
                component,
                line,
                column,
                message,
            } => write!(
                f,
                "line {line}, column {column}: entity {entity}, `{component}`: {message}"
            ),
        }
    }
}

impl std::error::Error for SceneProblem {}
