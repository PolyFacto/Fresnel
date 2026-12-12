//! Settings files written by hand, next to the content rather than in it: the game's project settings (ADR 0036)
//! and a sprite's pack settings (ADR 0072). What they share: settings named, explained and checked one by one, a
//! problem placed in the text or naming the setting out of its range, and the file written back as it is written
//! by hand, its heading comments kept and each setting under its meaning (ADR 0071).

use std::fmt::{self, Debug, Display};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use ron::extensions::Extensions;
use serde::de::DeserializeOwned;

use crate::{Error, ron_syntax};

/// Indentation of the settings in a written file.
const INDENT: &str = "    ";
/// What starts a comment line in RON.
const COMMENT: &str = "//";

/// A setting of a settings file: what the file names it, what it means, what it accepts.
pub trait FileSetting: Copy + Eq + Debug + 'static {
    /// The setting, as the file names it.
    fn name(self) -> &'static str;

    /// What the setting means, in a sentence: the comment written above it in the file, the editor's tooltip.
    fn meaning(self) -> &'static str;

    /// What the setting accepts, as a problem's message says it.
    fn expected(self) -> &'static str;
}

/// A settings file as the editor edits it: read from disk, its settings checked one by one, saved as written by
/// hand. It may hold values out of their range, which [`SettingsFile::problem`] names and which saving refuses.
pub trait SettingsFile: Clone + PartialEq + Debug {
    /// Its settings.
    type Setting: FileSetting;

    /// Every setting, in the order the file writes them.
    const SETTINGS: &'static [Self::Setting];

    /// Reads the file at `path`, a path on disk, without checking the values' ranges.
    ///
    /// # Errors
    ///
    /// [`Error::ReadSettings`] if the file cannot be read; the file's own error if it is not RON, holds a field
    /// the settings do not have, or a value of the wrong type.
    fn read(path: &Path) -> Result<Self, Error>;

    /// Why `setting` is not valid, if it is not: the check the settings get when they are loaded.
    fn problem(&self, setting: Self::Setting) -> Option<SettingsProblem<Self::Setting>>;

    /// Writes the settings to the file at `path` as it is written by hand: the comment lines heading the file
    /// there are kept, then each setting is written, its meaning as a comment above it.
    ///
    /// # Errors
    ///
    /// The file's own error if a setting is not valid, and nothing is written; [`Error::ReadSettings`] if the
    /// file there cannot be read for its heading comments (a file not there yet has none);
    /// [`Error::WriteSettings`] if it cannot be written.
    fn save(&self, path: &Path) -> Result<(), Error>;

    /// The first setting's [`problem`](Self::problem), in the file's order.
    fn first_problem(&self) -> Option<SettingsProblem<Self::Setting>> {
        Self::SETTINGS
            .iter()
            .find_map(|&setting| self.problem(setting))
    }
}

/// Why a settings file is not valid.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum SettingsProblem<S> {
    /// The text is not RON, holds a field the settings do not have, or a value of the wrong type.
    Syntax {
        /// Line of the problem, from 1.
        line: usize,
        /// Column of the problem, from 1.
        column: usize,
        /// What is wrong.
        message: String,
    },
    /// A value lies outside what the setting accepts ([`FileSetting::expected`]).
    OutOfRange {
        /// The setting.
        setting: S,
        /// The value given, as the file writes it.
        value: String,
    },
}

impl<S: FileSetting> Display for SettingsProblem<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax {
                line,
                column,
                message,
            } => write!(f, "line {line}, column {column}: {message}"),
            Self::OutOfRange { setting, value } => write!(
                f,
                "`{}` is {value}, expected {}",
                setting.name(),
                setting.expected()
            ),
        }
    }
}

/// Reads the settings file at `path` as text: `None` if there is none.
///
/// # Errors
///
/// [`Error::ReadSettings`] if it is there but cannot be read.
pub(crate) fn read_text(path: &Path) -> Result<Option<String>, Error> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::ReadSettings {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Reads a `T` from the text of a settings file, whose settings are written bare (`directions: 4`, not
/// `Some(4)`), placing a problem in the text.
pub(crate) fn parse<T: DeserializeOwned, S>(text: &str) -> Result<T, SettingsProblem<S>> {
    let options = ron::Options::default().with_default_extension(Extensions::IMPLICIT_SOME);
    options.from_str(text).map_err(|error| {
        let (line, column, message) = ron_syntax::locate(&error);
        SettingsProblem::Syntax {
            line,
            column,
            message,
        }
    })
}

/// Writes the file at `path`: the comment lines heading the file there now, then `body`.
///
/// # Errors
///
/// [`Error::ReadSettings`] if the file there cannot be read, [`Error::WriteSettings`] if it cannot be written.
pub(crate) fn write_keeping_heading(path: &Path, body: &str) -> Result<(), Error> {
    let old = read_text(path)?.unwrap_or_default();
    fs::write(path, format!("{}{body}", heading(&old))).map_err(|source| Error::WriteSettings {
        path: path.to_owned(),
        source,
    })
}

/// The text of the settings named `struct_name`: each setting given a value, under its meaning as a comment; a
/// setting without value is left out.
pub(crate) fn body<S: FileSetting>(
    struct_name: &str,
    settings: impl IntoIterator<Item = (S, Option<String>)>,
) -> String {
    let mut text = format!("{struct_name}(\n");
    for (setting, value) in settings {
        if let Some(value) = value {
            text.push_str(&format!(
                "{INDENT}{COMMENT} {}\n{INDENT}{}: {value},\n",
                setting.meaning(),
                setting.name(),
            ));
        }
    }
    text.push_str(")\n");
    text
}

/// The comment lines heading `text`, and the blank lines among them, with their line ends: what saving keeps.
pub(crate) fn heading(text: &str) -> &str {
    let length = text
        .split_inclusive('\n')
        .take_while(|line| {
            let line = line.trim();
            line.is_empty() || line.starts_with(COMMENT)
        })
        .map(str::len)
        .sum();
    &text[..length]
}

/// `path` with each name followed by `..` taken out with it (`content/../target/kit` reads `target/kit`): the same
/// place unless a name is a link, written as a person would. A `..` climbing above the path's start stays.
#[must_use]
pub fn simplified_path(path: &Path) -> PathBuf {
    let mut simplified = PathBuf::new();
    for component in path.components() {
        let follows_a_name = matches!(
            simplified.components().next_back(),
            Some(Component::Normal(_))
        );
        if component == Component::ParentDir && follows_a_name {
            simplified.pop();
        } else {
            simplified.push(component);
        }
    }
    simplified
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_heading_is_the_comments_before_the_settings() {
        assert_eq!(
            heading("// One.\n\n// Two.\n(\n// Inside.\n)"),
            "// One.\n\n// Two.\n"
        );
        assert_eq!(heading("ProjectSettings()\n// After.\n"), "");
        assert_eq!(heading(""), "");
    }

    #[test]
    fn a_path_is_simplified_without_needless_climbs() {
        assert_eq!(
            simplified_path(Path::new("crates/editor/../content/./sprites")),
            Path::new("crates/content/sprites")
        );
        assert_eq!(
            simplified_path(Path::new("../art/../art")),
            Path::new("../art")
        );
    }
}
