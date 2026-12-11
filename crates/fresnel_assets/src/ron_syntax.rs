//! Where RON text the crate reads goes wrong: the description of the problems it reports, and the decoding of
//! the game's data files.

use std::fmt;

use ron::error::SpannedError;
use serde::de::DeserializeOwned;

/// A place in a text: its line and column, from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TextPosition {
    pub(crate) line: usize,
    pub(crate) column: usize,
}

impl TextPosition {
    /// The start of a text.
    const START: Self = Self { line: 1, column: 1 };

    /// Where `part`, a slice of `text`, starts in `text`.
    ///
    /// # Panics
    ///
    /// If `part` does not lie within `text`: a bug in the calling code.
    pub(crate) fn of(part: &str, text: &str) -> Self {
        let offset = (part.as_ptr() as usize)
            .checked_sub(text.as_ptr() as usize)
            .filter(|&offset| offset + part.len() <= text.len())
            .expect("the part is a slice of the text");
        let before = &text[..offset];
        let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
        Self {
            line: before.matches('\n').count() + 1,
            column: before[line_start..].chars().count() + 1,
        }
    }

    /// Where `inner`, a place of a text that starts here, lies in the text around it.
    fn enclosing(self, inner: Self) -> Self {
        if inner.line == 1 {
            Self {
                line: self.line,
                column: self.column + inner.column - 1,
            }
        } else {
            Self {
                line: self.line + inner.line - 1,
                column: inner.column,
            }
        }
    }
}

/// RON text that does not read as the value expected: where it goes wrong, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RonProblem {
    /// Line of the problem, from 1.
    pub line: usize,
    /// Column of the problem, from 1.
    pub column: usize,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for RonProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.message
        )
    }
}

impl std::error::Error for RonProblem {}

/// Reads a `T` from the RON text `bytes`: the decoding of a data file of the game's content (the surfaces, the
/// ball's tuning). A field `T` refuses (`#[serde(deny_unknown_fields)]`) is a problem, placed in the text.
///
/// # Errors
///
/// If the text is not RON, or not a `T`.
pub fn decode_ron<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, RonProblem> {
    ron::de::from_bytes(bytes).map_err(|error| {
        let (line, column, message) = locate(&error);
        RonProblem {
            line,
            column,
            message,
        }
    })
}

/// Where `error` lies in the text and what it is: its line and column, from 1, and its message.
pub(crate) fn locate(error: &SpannedError) -> (usize, usize, String) {
    locate_from(error, TextPosition::START)
}

/// Where `error`, found in a part of a text starting at `origin`, lies in the whole text, and what it is: its line
/// and column, from 1, and its message.
pub(crate) fn locate_from(error: &SpannedError, origin: TextPosition) -> (usize, usize, String) {
    let at = origin.enclosing(TextPosition {
        line: error.span.start.line,
        column: error.span.start.col,
    });
    (at.line, at.column, error.code.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_found_by_line_and_column() {
        let text = "(\n    é: (1, 2),\n)";
        let part = &text[text.find("(1").unwrap()..];
        assert_eq!(
            TextPosition::of(part, text),
            TextPosition { line: 2, column: 8 }
        );
        assert_eq!(TextPosition::of(text, text), TextPosition::START);
    }

    #[test]
    fn errors_in_a_part_are_placed_in_the_whole_text() {
        let origin = TextPosition { line: 4, column: 9 };
        let error = ron::from_str::<(u8, u8)>("(1, x)").unwrap_err();
        let (line, column, _) = locate_from(&error, origin);
        assert_eq!((line, column), (4, 13), "on the part's first line");
        let error = ron::from_str::<(u8, u8)>("(\n  1,\n  x)").unwrap_err();
        let (line, column, _) = locate_from(&error, origin);
        assert_eq!((line, column), (6, 3), "on a later line");
    }
}
