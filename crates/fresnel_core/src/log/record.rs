//! A log record: one message with its context.

use std::fmt;
use std::thread::{Thread, ThreadId};

use super::level::Level;
use super::timestamp::UtcTimestamp;

/// One emitted message, with the context written alongside it in log lines.
pub(crate) struct Record<'a> {
    pub(crate) level: Level,
    pub(crate) module_path: &'a str,
    pub(crate) timestamp: UtcTimestamp,
    pub(crate) thread: ThreadLabel<'a>,
    pub(crate) message: &'a str,
}

/// How a thread is identified in log lines: its name, or its id when it has none.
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
