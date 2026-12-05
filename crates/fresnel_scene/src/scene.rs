//! The scene asset: the text of a scene file, and the groups it includes, read by the
//! [`SceneLoader`].

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use fresnel_assets::{Asset, AssetLoader};
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

use crate::include::INCLUDE_NAME;

/// The extension of the scene files, without the dot.
pub const SCENE_EXTENSION: &str = "scene";

/// A scene file, loaded through [`Assets`](fresnel_assets::Assets): a set of entities, and the
/// resources they need, written in the text format of the ECS.
///
/// A scene spawns its entities into a world through [`Scenes`](crate::Scenes). A reusable group
/// of entities is a scene too, which other scenes include (see [`Include`](crate::Include)).
pub struct Scene {
    /// The state of the world the scene spawns, in the text format of the ECS. Shared, so that the
    /// scene is read through its [`Assets`](fresnel_assets::Assets) while they load its handles.
    text: Arc<str>,
    /// The paths of the groups its entities include, sorted, each once.
    includes: Vec<String>,
}

impl Asset for Scene {}

impl Scene {
    /// Reads a scene from its text, and finds the groups it includes.
    ///
    /// The types of the components and of the resources are not checked here: the scene is read
    /// with them when it spawns.
    ///
    /// # Errors
    ///
    /// Fails if the text is not a state of a world in the text format of the ECS.
    fn parse(text: String) -> Result<Self, SceneFileError> {
        let file: SceneFile = ron::from_str(&text).map_err(SceneFileError::new)?;
        let mut includes: Vec<String> = file
            .entities
            .into_values()
            .filter_map(|entity| entity.0)
            .collect();
        includes.sort_unstable();
        includes.dedup();
        Ok(Self {
            text: text.into(),
            includes,
        })
    }

    /// The state of the world the scene spawns, in the text format of the ECS.
    pub(crate) fn text(&self) -> Arc<str> {
        Arc::clone(&self.text)
    }

    /// The paths of the groups the entities of the scene include, sorted, each once.
    pub(crate) fn includes(&self) -> &[String] {
        &self.includes
    }
}

/// What the loader reads of a scene file: the include of each entity. The resources and the other
/// components are skipped.
#[derive(Deserialize)]
#[serde(rename = "World")]
struct SceneFile {
    #[serde(default)]
    entities: BTreeMap<u32, EntityInclude>,
}

/// The path of the group an entity includes, if any.
struct EntityInclude(Option<String>);

impl<'de> Deserialize<'de> for EntityInclude {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(EntityIncludeVisitor)
    }
}

struct EntityIncludeVisitor;

impl<'de> Visitor<'de> for EntityIncludeVisitor {
    type Value = EntityInclude;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a map of the components of an entity by name")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<EntityInclude, A::Error> {
        let mut include = None;
        while let Some(name) = map.next_key::<String>()? {
            if name == INCLUDE_NAME {
                include = Some(map.next_value::<String>()?);
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(EntityInclude(include))
    }
}

/// Reads the [`Scene`] of a `.scene` file.
///
/// The asset manager does not register it on its own: a game registers it once, with
/// [`Assets::register_loader`](fresnel_assets::Assets::register_loader).
pub struct SceneLoader;

impl AssetLoader for SceneLoader {
    type Asset = Scene;
    type Error = SceneFileError;

    fn extensions(&self) -> &[&str] {
        &[SCENE_EXTENSION]
    }

    fn load(&self, bytes: &[u8]) -> Result<Scene, SceneFileError> {
        let text = std::str::from_utf8(bytes).map_err(|error| {
            SceneFileError::new(format_args!("the scene is not UTF-8 text: {error}"))
        })?;
        Scene::parse(text.to_owned())
    }
}

/// Why a scene file is not a valid scene.
///
/// Its message says what went wrong, with the line and the column of the mistake.
#[derive(Debug)]
pub struct SceneFileError {
    message: String,
}

impl SceneFileError {
    fn new(message: impl fmt::Display) -> Self {
        Self {
            message: message.to_string(),
        }
    }
}

impl fmt::Display for SceneFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SceneFileError {}
