//! Error type of `fresnel_tools`.

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

use fresnel_assets::{ShadowCasting, ShadowMeshProblem};

use crate::blender::BLENDER_ENV_VAR;
use crate::cli::USAGE;
use crate::collision::CollisionError;

/// Errors reported by the tools.
#[derive(Debug)]
pub(crate) enum Error {
    /// The command line is wrong: the problem, shown with the usage.
    Usage(String),
    /// The project settings, or a model's pack settings, cannot be read, or are invalid.
    Settings(fresnel_assets::Error),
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
    /// The sprite was rendered otherwise than its settings now ask for: it must be rendered again.
    RenderedOtherwise {
        /// The directory the sprite was rendered into.
        rendered: PathBuf,
        /// What changed.
        change: RenderChange,
        /// The settings file asking for it: the model's pack settings, or the project's.
        settings: PathBuf,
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
    /// A rendered frame cannot be read.
    ReadFrame {
        /// The frame's file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// A rendered frame is not what the contract says: not a PNG image, or not of its layer's format or the
    /// sprite's size.
    InvalidFrame {
        /// The frame's file.
        path: PathBuf,
        /// What is wrong.
        problem: String,
    },
    /// A rendered frame covers more pixels than an atlas page holds.
    FrameTooLarge {
        /// The frame's albedo file.
        path: PathBuf,
        /// Width and height of the pixels it covers.
        size_px: (u32, u32),
        /// Largest side of a page, in pixels.
        max_px: u32,
    },
    /// The sprite would be packed into the directory it was rendered into, overwriting its description.
    OutputIsInput {
        /// The directory.
        path: PathBuf,
    },
    /// A packed file cannot be written, or a former one removed.
    WriteOutput {
        /// The file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// A model's collision cannot be exported or carried.
    Collision(CollisionError),
    /// The job system's workers cannot be started.
    Jobs(fresnel_jobs::Error),
    /// What the render script exported of the model's shadow mesh is not valid: a bug of the script.
    InvalidShadowSource {
        /// What is wrong.
        problem: String,
    },
    /// A shadow mesh, or the script's export of it, cannot be read.
    ReadShadow {
        /// The file.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// The light test's captures cannot be read, or there are none.
    ReadCaptures {
        /// The captures' directory.
        path: PathBuf,
        /// What is wrong.
        problem: String,
    },
    /// A rendered shadow mesh is not valid.
    InvalidShadow {
        /// The file.
        path: PathBuf,
        /// What is wrong.
        problem: ShadowMeshProblem,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(problem) => write!(f, "{problem}\n\n{USAGE}"),
            Self::Settings(error) => write!(f, "{error}"),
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
            Self::RenderedOtherwise {
                rendered,
                change,
                settings,
            } => {
                let (found, expected) = change.found_and_expected();
                write!(
                    f,
                    "`{}` was rendered {found}, where `{}` asks for {expected}: render it again",
                    rendered.display(),
                    settings.display()
                )
            }
            Self::MissingFrames { count, first } => write!(
                f,
                "{count} rendered frames are missing, the first one being `{}`",
                first.display()
            ),
            Self::ReadFrame { path, source } => {
                write!(f, "cannot read frame `{}`: {source}", path.display())
            }
            Self::InvalidFrame { path, problem } => {
                write!(f, "invalid frame `{}`: {problem}", path.display())
            }
            Self::FrameTooLarge {
                path,
                size_px: (width, height),
                max_px,
            } => write!(
                f,
                "frame `{}` covers {width}×{height} px: with its margin, more than an atlas page of \
                 {max_px}×{max_px} px holds",
                path.display()
            ),
            Self::OutputIsInput { path } => write!(
                f,
                "cannot pack into `{}`, the directory the sprite was rendered into: its description would be \
                 overwritten",
                path.display()
            ),
            Self::WriteOutput { path, source } => {
                write!(f, "cannot write `{}`: {source}", path.display())
            }
            Self::Collision(error) => write!(f, "{error}"),
            Self::Jobs(error) => write!(f, "cannot start the job system: {error}"),
            Self::InvalidShadowSource { problem } => write!(
                f,
                "the render script exported an invalid shadow mesh (a bug of the script): {problem}"
            ),
            Self::ReadShadow { path, source } => {
                write!(f, "cannot read shadow mesh `{}`: {source}", path.display())
            }
            Self::ReadCaptures { path, problem } => {
                write!(f, "captures `{}`: {problem}", path.display())
            }
            Self::InvalidShadow { path, problem } => {
                write!(f, "invalid shadow mesh `{}`: {problem}", path.display())
            }
        }
    }
}

/// What a sprite was rendered with that its settings no longer ask for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RenderChange {
    /// The directions it was rendered from.
    Directions {
        /// Directions it was rendered from.
        found: u32,
        /// Directions the settings ask for.
        expected: u32,
    },
    /// What casts the shadows of a static sprite.
    Shadow {
        /// How it was rendered casting them.
        found: ShadowCasting,
        /// How the settings ask for them to be cast.
        expected: ShadowCasting,
    },
    /// Whether it is a decal's texture, rendered from straight above.
    Decal {
        /// Whether it was rendered as one.
        found: bool,
        /// Whether the settings say it is one.
        expected: bool,
    },
}

impl RenderChange {
    /// How the sprite was rendered, and what its settings ask for, as the error says them.
    fn found_and_expected(&self) -> (String, String) {
        match self {
            Self::Directions { found, expected } => {
                (format!("from {found} directions"), expected.to_string())
            }
            Self::Shadow { found, expected } => (
                format!("casting its shadows by `{}`", found.name()),
                format!("`{}`", expected.name()),
            ),
            Self::Decal { found, expected } => {
                let kind = |is_decal: bool| if is_decal { "a decal" } else { "a sprite" };
                (format!("as {}", kind(*found)), kind(*expected).to_owned())
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Settings(error) => Some(error),
            Self::CreateOutput { source, .. }
            | Self::WriteScript { source, .. }
            | Self::RunBlender { source, .. }
            | Self::ReadDescription { source, .. }
            | Self::ReadFrame { source, .. }
            | Self::ReadShadow { source, .. }
            | Self::WriteOutput { source, .. } => Some(source),
            Self::Collision(error) => error.source(),
            Self::Jobs(error) => Some(error),
            Self::InvalidShadow { problem, .. } => Some(problem),
            Self::Usage(_)
            | Self::ModelNotFound { .. }
            | Self::BlenderFailed { .. }
            | Self::InvalidDescription { .. }
            | Self::RenderedOtherwise { .. }
            | Self::MissingFrames { .. }
            | Self::InvalidFrame { .. }
            | Self::FrameTooLarge { .. }
            | Self::OutputIsInput { .. }
            | Self::InvalidShadowSource { .. }
            | Self::ReadCaptures { .. } => None,
        }
    }
}

impl From<fresnel_assets::Error> for Error {
    fn from(error: fresnel_assets::Error) -> Self {
        Self::Settings(error)
    }
}

impl From<CollisionError> for Error {
    fn from(error: CollisionError) -> Self {
        Self::Collision(error)
    }
}
