//! Where RON text the crate reads goes wrong: the description of the problems it reports.

use ron::error::SpannedError;

/// Where `error` lies in the text and what it is: its line and column, from 1, and its message.
pub(crate) fn locate(error: &SpannedError) -> (usize, usize, String) {
    (
        error.span.start.line,
        error.span.start.col,
        error.code.to_string(),
    )
}
