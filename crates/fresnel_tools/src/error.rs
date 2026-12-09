//! Error type of `fresnel_tools`.

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

use crate::blender::BLENDER_ENV_VAR;
use crate::cli::USAGE;

/// Errors reported by the tools.
#[derive(Debug)]
pub(crate) enum Error {
    /// The command line is wrong: the problem, shown with the usage.
    Usage(String),
    /// The project settings cannot be read, or are invalid.
    ProjectSettings(fresnel_assets::Error),
    /// The model's Blender file does not exist.
    ModelNotFound {
        /// The path given.
        path: PathBuf,
    },
    /// The output directory cannot be created.
    CreateOutput {
        /// The directory.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// A script cannot be written to the temporary directory for Blender to run.
    WriteScript {
        /// The file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// Blender cannot be started, or waited for.
    RunBlender {
        /// Blender's executable.
        executable: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// Blender ended with a failure: the script reported an error, or Blender itself failed.
    BlenderFailed {
        /// How Blender ended.
        status: ExitStatus,
    },
    /// The rendered sprite's description cannot be read.
    ReadDescription {
        /// The description file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// The rendered sprite's description is not valid.
    InvalidDescription {
        /// The description file.
        path: PathBuf,
        /// What is wrong, with its line and column if it is the syntax.
        problem: String,
    },
    /// Frames the rendered sprite's description promises are missing.
    MissingFrames {
        /// How many are missing.
        count: usize,
        /// The first one missing.
        first: PathBuf,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(problem) => write!(f, "{problem}\n\n{USAGE}"),
            Self::ProjectSettings(error) => write!(f, "{error}"),
            Self::ModelNotFound { path } => write!(f, "model `{}` not found", path.display()),
            Self::CreateOutput { path, source } => {
                write!(
                    f,
                    "cannot create output directory `{}`: {source}",
                    path.display()
                )
            }
            Self::WriteScript { path, source } => {
                write!(
                    f,
                    "cannot write Blender script `{}`: {source}",
                    path.display()
                )
            }
            Self::RunBlender { executable, source } => write!(
                f,
                "cannot run Blender `{}`: {source}; name it with `--blender <executable>` or the \
                 {BLENDER_ENV_VAR} environment variable",
                executable.display()
            ),
            Self::BlenderFailed { status } => write!(f, "Blender failed ({status})"),
            Self::ReadDescription { path, source } => {
                write!(
                    f,
                    "cannot read sprite description `{}`: {source}",
                    path.display()
                )
            }
            Self::InvalidDescription { path, problem } => {
                write!(
                    f,
                    "invalid sprite description `{}`: {problem}",
                    path.display()
                )
            }
            Self::MissingFrames { count, first } => write!(
                f,
                "{count} rendered frames are missing, the first one being `{}`",
                first.display()
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ProjectSettings(error) => Some(error),
            Self::CreateOutput { source, .. }
            | Self::WriteScript { source, .. }
            | Self::RunBlender { source, .. }
            | Self::ReadDescription { source, .. } => Some(source),
            Self::Usage(_)
            | Self::ModelNotFound { .. }
            | Self::BlenderFailed { .. }
            | Self::InvalidDescription { .. }
            | Self::MissingFrames { .. } => None,
        }
    }
}

impl From<fresnel_assets::Error> for Error {
    fn from(error: fresnel_assets::Error) -> Self {
        Self::ProjectSettings(error)
    }
}
