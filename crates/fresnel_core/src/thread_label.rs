//! How a thread is identified in logs and profiles.

use std::fmt;
use std::thread::{Thread, ThreadId};

/// A thread's name, or its id when it has none.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ThreadLabel<'a> {
    Named(&'a str),
    Unnamed(ThreadId),
}

impl<'a> ThreadLabel<'a> {
    pub(crate) fn of(thread: &'a Thread) -> Self {
        thread
            .name()
            .map_or_else(|| Self::Unnamed(thread.id()), Self::Named)
    }
}

impl fmt::Display for ThreadLabel<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => f.write_str(name),
            Self::Unnamed(id) => write!(f, "{id:?}"),
        }
    }
}
