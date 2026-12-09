//! Error type of `fresnel_assets`.

use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::{PathRule, VirtualPath};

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
    /// A file could not be read from the layer that provides it.
    Read {
        /// The path of the file.
        path: VirtualPath,
        /// Name of the layer that provides it.
        layer: String,
        /// Underlying I/O error.
        source: io::Error,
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
            Self::Read {
                path,
                layer,
                source,
            } => {
                write!(f, "cannot read `{path}` from layer `{layer}`: {source}")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Mount { source, .. } | Self::Read { source, .. } => Some(source),
            Self::InvalidPath { .. }
            | Self::NotFound { .. }
            | Self::NotAFile { .. }
            | Self::NotADirectory { .. } => None,
        }
    }
}
