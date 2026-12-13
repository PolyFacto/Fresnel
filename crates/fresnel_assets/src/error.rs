//! Error type of `fresnel_assets`.

use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::{
    Handle, PackSetting, PathRule, SaveProblem, Scene, Setting, SettingsProblem, VirtualPath,
};

/// Errors reported by `fresnel_assets`.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A virtual path breaks one of the [`PathRule`]s.
    InvalidPath {
        /// The path, as written.
        path: String,
        /// The rule it breaks.
        rule: PathRule,
    },
    /// A directory of a layer could not be read while the layer was mounted: the layer was not mounted.
    Mount {
        /// Name of the layer.
        layer: String,
        /// The directory on disk that could not be read.
        directory: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// No layer holds this path.
    NotFound {
        /// The path looked for.
        path: VirtualPath,
    },
    /// The path names a directory where a file was expected.
    NotAFile {
        /// The path of the directory.
        path: VirtualPath,
    },
    /// The path names a file where a directory was expected.
    NotADirectory {
        /// The path of the file.
        path: VirtualPath,
    },
    /// A file or a directory lies at this path already, or one whose name differs only by case (which Windows
    /// cannot hold side by side).
    Exists {
        /// The path asked for.
        path: VirtualPath,
    },
    /// An entry cannot be moved or copied into itself.
    IntoItself {
        /// The entry moved or copied.
        from: VirtualPath,
        /// Where it was asked to go: inside it.
        to: VirtualPath,
    },
    /// A file or a directory of a layer could not be moved, copied, removed or made on disk.
    Change {
        /// The entry on disk.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// A file could not be read from the layer that provides it.
    Read {
        /// The path of the file.
        path: VirtualPath,
        /// Name of the layer that provides it.
        layer: String,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// A settings file (the project's, a sprite's pack settings) could not be read.
    ReadSettings {
        /// The file on disk.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// The project settings file is not valid.
    InvalidProjectSettings {
        /// The file on disk.
        path: PathBuf,
        /// What is wrong with it.
        problem: SettingsProblem<Setting>,
    },
    /// A sprite's pack settings file is not valid.
    InvalidPackSettings {
        /// The file on disk.
        path: PathBuf,
        /// What is wrong with it.
        problem: SettingsProblem<PackSetting>,
    },
    /// A settings file could not be written.
    WriteSettings {
        /// The file on disk.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// The scene to save was not spawned by the world's `SceneSpawner`.
    SceneNotSpawned {
        /// The scene.
        scene: Handle<Scene>,
    },
    /// A component of a scene's entity cannot be written to its file.
    SaveScene {
        /// The entity's number in the scene file.
        entity: u32,
        /// The component's name in scene files.
        component: &'static str,
        /// Why it cannot be written.
        problem: SaveProblem,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath { path, rule } => write!(f, "invalid virtual path `{path}`: {rule}"),
            Self::Mount {
                layer,
                directory,
                source,
            } => write!(
                f,
                "cannot mount layer `{layer}`: cannot read directory `{}`: {source}",
                directory.display()
            ),
            Self::NotFound { path } => write!(f, "`{path}` not found in any layer"),
            Self::NotAFile { path } => write!(f, "`{path}` is a directory, not a file"),
            Self::NotADirectory { path } => write!(f, "`{path}` is a file, not a directory"),
            Self::Exists { path } => write!(f, "`{path}` exists already"),
            Self::IntoItself { from, to } => {
                write!(f, "cannot put `{from}` into itself, at `{to}`")
            }
            Self::Change { path, source } => {
                write!(f, "cannot change `{}` on disk: {source}", path.display())
            }
            Self::Read {
                path,
                layer,
                source,
            } => {
                write!(f, "cannot read `{path}` from layer `{layer}`: {source}")
            }
            Self::ReadSettings { path, source } => {
                write!(f, "cannot read settings `{}`: {source}", path.display())
            }
            Self::InvalidProjectSettings { path, problem } => {
                write!(
                    f,
                    "invalid project settings `{}`: {problem}",
                    path.display()
                )
            }
            Self::InvalidPackSettings { path, problem } => {
                write!(f, "invalid pack settings `{}`: {problem}", path.display())
            }
            Self::WriteSettings { path, source } => {
                write!(f, "cannot write settings `{}`: {source}", path.display())
            }
            Self::SceneNotSpawned { scene } => {
                write!(f, "cannot save scene {scene:?}: it was not spawned")
            }
            Self::SaveScene {
                entity,
                component,
                problem,
            } => write!(
                f,
                "cannot save entity {entity} of the scene: cannot write `{component}`: {problem}"
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Mount { source, .. }
            | Self::Read { source, .. }
            | Self::ReadSettings { source, .. }
            | Self::WriteSettings { source, .. }
            | Self::Change { source, .. } => Some(source),
            Self::SaveScene { problem, .. } => Some(problem),
            Self::InvalidPath { .. }
            | Self::InvalidProjectSettings { .. }
            | Self::InvalidPackSettings { .. }
            | Self::SceneNotSpawned { .. }
            | Self::NotFound { .. }
            | Self::NotAFile { .. }
            | Self::NotADirectory { .. }
            | Self::Exists { .. }
            | Self::IntoItself { .. } => None,
        }
    }
}
