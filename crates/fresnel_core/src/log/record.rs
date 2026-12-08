//! A log record: one message with its context.

use super::level::Level;
use super::timestamp::UtcTimestamp;
use crate::thread_label::ThreadLabel;

/// One emitted message, with the context written alongside it in log lines.
pub(crate) struct Record<'a> {
    pub(crate) level: Level,
    pub(crate) module_path: &'a str,
    pub(crate) timestamp: UtcTimestamp,
    pub(crate) thread: ThreadLabel<'a>,
    pub(crate) message: &'a str,
}
