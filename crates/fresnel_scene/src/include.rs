//! The component that includes a reusable group of entities in a scene.

use fresnel_ecs::{Component, SerialiseMode};
use serde::{Deserialize, Serialize};

/// The name of [`Include`] in the formats of the ECS, which the loader of the scenes looks for.
pub(crate) const INCLUDE_NAME: &str = "include";

/// Includes a reusable group of entities, defined in a scene file of its own, where the entity that
/// holds it is.
///
/// When [`Scenes`](crate::Scenes) spawns a scene, each of its entities that holds an `Include`
/// spawns the scene at `path` too, the group. The [`Position`](fresnel_spatial::Position) of each
/// entity of the group is offset by the position of the entity that includes it, so that the same
/// group can be placed in several places. The entity that includes the group stays, and is
/// despawned with the scene.
///
/// The text format writes it as the path alone:
///
/// ```ron
/// 3: {
///     "include": "groups/tree.scene",
///     "position": (4.0, 2.0, 0.0),
/// },
/// ```
///
/// Snapshots leave it out: no system of the simulation reads it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Include {
    /// The path of the scene file of the group, relative to the root folder of the assets, with
    /// `/` between the folders.
    pub path: String,
}

impl Include {
    /// Includes the group of the scene file at `path`, relative to the root folder of the assets.
    #[must_use]
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into() }
    }
}

impl Component for Include {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde(INCLUDE_NAME);
}
