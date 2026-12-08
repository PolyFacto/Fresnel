//! Errors of the job system.

use std::fmt;
use std::io;

use crate::graph::TaskId;

/// What can go wrong when creating a pool or building a task graph.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The OS refused to create worker thread `index`.
    SpawnWorker {
        /// Index of the worker that could not be created.
        index: usize,
        /// Error reported by the OS.
        source: io::Error,
    },
    /// A task was given a dependency that is not a task of the same graph added before it.
    UnknownDependency {
        /// The dependency that was not found.
        dependency: TaskId,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SpawnWorker { index, source } => {
                write!(f, "cannot create job system worker {index}: {source}")
            }
            Self::UnknownDependency { dependency } => {
                write!(f, "task dependency {dependency:?} is not in the graph")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SpawnWorker { source, .. } => Some(source),
            Self::UnknownDependency { .. } => None,
        }
    }
}
