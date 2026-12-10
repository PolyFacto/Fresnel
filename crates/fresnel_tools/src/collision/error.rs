//! Why a model's collision cannot be exported or carried into the content.

use std::fmt;
use std::io;
use std::path::PathBuf;

use fresnel_assets::{CollisionProblem, SurfacesProblem};

use super::FaceProblem;

/// Errors of a model's collision.
#[derive(Debug)]
pub(crate) enum CollisionError {
    /// The game's list of surfaces cannot be read.
    ReadSurfaces {
        /// The file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// The game's list of surfaces is not valid.
    InvalidSurfaces {
        /// The file.
        path: PathBuf,
        /// What is wrong.
        problem: SurfacesProblem,
    },
    /// What the render script exported of the model's collision is not valid: a bug of the script.
    InvalidSource {
        /// What is wrong.
        problem: String,
    },
    /// Collided faces of the model have no material, or a surface the game does not list.
    CollidedFaces {
        /// The game's list of surfaces.
        surfaces: PathBuf,
        /// The surfaces it lists.
        listed: Vec<String>,
        /// Each mistake, once.
        problems: Vec<FaceProblem>,
    },
    /// A collision file, or the script's export, cannot be read.
    Read {
        /// The file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// A rendered collision file is not valid.
    Invalid {
        /// The file.
        path: PathBuf,
        /// What is wrong.
        problem: CollisionProblem,
    },
}

impl fmt::Display for CollisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadSurfaces { path, source } => write!(
                f,
                "cannot read the game's surfaces `{}`: {source}",
                path.display()
            ),
            Self::InvalidSurfaces { path, problem } => write!(
                f,
                "invalid list of surfaces `{}`: {problem}",
                path.display()
            ),
            Self::InvalidSource { problem } => write!(
                f,
                "the render script exported an invalid collision (a bug of the script): {problem}"
            ),
            Self::CollidedFaces {
                surfaces,
                listed,
                problems,
            } => {
                write!(
                    f,
                    "the model's collision is refused; the game's surfaces, listed in `{}`, are {}:",
                    surfaces.display(),
                    listed.join(", ")
                )?;
                for problem in problems {
                    write!(f, "\n  - {problem}")?;
                }
                Ok(())
            }
            Self::Read { path, source } => {
                write!(f, "cannot read collision `{}`: {source}", path.display())
            }
            Self::Invalid { path, problem } => {
                write!(f, "invalid collision `{}`: {problem}", path.display())
            }
        }
    }
}

impl std::error::Error for CollisionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadSurfaces { source, .. } | Self::Read { source, .. } => Some(source),
            Self::InvalidSurfaces { problem, .. } => Some(problem),
            Self::Invalid { problem, .. } => Some(problem),
            Self::InvalidSource { .. } | Self::CollidedFaces { .. } => None,
        }
    }
}
