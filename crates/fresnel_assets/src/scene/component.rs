//! What a component needs to be written in scene files: its name there, and the form it takes.

use std::fmt::{self, Display};

use fresnel_ecs::{Component, World};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::report::short_type_name;
use crate::{Asset, Assets, Handle, VirtualFileSystem, VirtualPath};

/// Steps per degree that angles are rounded to when written: thousandths of a degree. An angle read from a file
/// goes through radians, which would otherwise come back as `90.00001`; the file stays as written.
const ANGLE_STEPS_PER_DEG: f32 = 1_000.0;

/// `radians` in degrees, as scene files write angles: rounded to thousandths of a degree, so that an angle read
/// from a file is written back as it was.
#[must_use]
pub fn saved_degrees(radians: f32) -> f32 {
    (radians.to_degrees() * ANGLE_STEPS_PER_DEG).round() / ANGLE_STEPS_PER_DEG
}

/// A component that scene files can hold: its name in them, and the form it takes there.
///
/// The form, [`Saved`](Self::Saved), is what the file holds: assets named by their virtual path rather than by
/// handle, angles in degrees, and only what describes the scene (not what the game computes while it runs). It
/// is read and written through `serde`, as RON; it should refuse fields it does not have
/// (`#[serde(deny_unknown_fields)]`), so that a misspelled field is reported rather than ignored, and give a
/// default value to the fields files may leave out (`#[serde(default)]`). It writes every field: scene files
/// leave out those at their default value themselves ([`save_scene`](crate::save_scene)), and the editor shows
/// them all.
///
/// A component becomes known to scenes once registered in the [`SceneRegistry`](crate::SceneRegistry).
///
/// ```
/// use fresnel_assets::{SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext};
/// use fresnel_ecs::Component;
///
/// /// Hit points, written `Health: 30` in scene files.
/// struct Health(u32);
/// impl Component for Health {}
///
/// impl SceneComponent for Health {
///     const NAME: &'static str = "Health";
///     type Saved = u32;
///
///     fn from_saved(saved: u32, _: &mut SceneLoadContext) -> Self {
///         Self(saved)
///     }
///
///     fn to_saved(&self, _: &SceneSaveContext) -> Result<u32, SaveProblem> {
///         Ok(self.0)
///     }
/// }
/// ```
pub trait SceneComponent: Component {
    /// The component's name in scene files, unique among scene components: `Position`. Changing it breaks the
    /// files that hold the component; the type's name in the code can change freely.
    const NAME: &'static str;

    /// The form the component takes in scene files.
    type Saved: Serialize + DeserializeOwned + 'static;

    /// The component that `saved`, read from a scene file, describes. The assets it names start loading through
    /// `context`.
    fn from_saved(saved: Self::Saved, context: &mut SceneLoadContext<'_>) -> Self;

    /// The component's form in scene files. The paths of the assets it holds come from `context`.
    ///
    /// # Errors
    ///
    /// [`SaveProblem::AssetWithoutPath`] if the component holds an asset made in code, which no file names.
    fn to_saved(&self, context: &SceneSaveContext<'_>) -> Result<Self::Saved, SaveProblem>;
}

/// What a component read from a scene file reaches: the assets it names, which start loading.
pub struct SceneLoadContext<'a> {
    pub(super) world: &'a mut World,
    pub(super) files: &'a VirtualFileSystem,
}

impl SceneLoadContext<'_> {
    /// The handle of the asset at `path`, from the world's [`Assets<T>`] resource (see [`Assets::load`]): it
    /// starts loading in the background, if it was not asked for already. Without the resource, the world gets
    /// an empty one first.
    pub fn load<T: Asset>(&mut self, path: &VirtualPath) -> Handle<T> {
        let mut assets = self
            .world
            .remove_resource::<Assets<T>>()
            .unwrap_or_default();
        let handle = assets.load(self.files, path);
        self.world.insert_resource(assets);
        handle
    }
}

/// What a component written to a scene file reaches: the paths of the assets it holds.
pub struct SceneSaveContext<'a> {
    pub(super) world: &'a World,
}

impl SceneSaveContext<'_> {
    /// The path the asset of `handle` was loaded from, in the world's [`Assets<T>`] resource.
    ///
    /// # Errors
    ///
    /// [`SaveProblem::AssetWithoutPath`] if the asset was made in code ([`Assets::add`]), or `handle` names no
    /// asset of the resource.
    pub fn path<T: Asset>(&self, handle: Handle<T>) -> Result<VirtualPath, SaveProblem> {
        self.world
            .resource::<Assets<T>>()
            .and_then(|assets| assets.path(handle))
            .cloned()
            .ok_or(SaveProblem::AssetWithoutPath {
                asset: short_type_name::<T>(),
            })
    }
}

/// Why a component cannot be written to a scene file.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SaveProblem {
    /// The component holds an asset made in code, which no file names.
    AssetWithoutPath {
        /// The asset's type, without its module path: `Texture`.
        asset: &'static str,
    },
    /// The component's form cannot be written as RON.
    Serialize {
        /// What went wrong.
        message: String,
    },
}

impl Display for SaveProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AssetWithoutPath { asset } => {
                write!(f, "it holds a `{asset}` made in code, which no file names")
            }
            Self::Serialize { message } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for SaveProblem {}
