//! Formatting of records into log lines.
//!
//! Line layout: `2026-12-08T10:15:32.123Z WARN  [main] fresnel_render::pipeline: message`.

use std::fmt::{self, Write};

use super::level::Level;
use super::record::Record;

/// Whether a line carries ANSI color escape sequences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    /// Plain text, for files and non-terminal outputs.
    Plain,
    /// ANSI colors, for terminals.
    Colored,
}

/// Width of the level column: the longest level name (`ERROR`, `DEBUG`, `TRACE`).
const LEVEL_COLUMN_WIDTH: usize = 5;

/// ANSI escape sequences used by [`Style::Colored`].
mod ansi {
    pub(super) const RESET: &str = "\x1b[0m";
    pub(super) const DIM: &str = "\x1b[2m";
    pub(super) const BOLD_RED: &str = "\x1b[1;31m";
    pub(super) const YELLOW: &str = "\x1b[33m";
    pub(super) const GREEN: &str = "\x1b[32m";
    pub(super) const BLUE: &str = "\x1b[34m";
    pub(super) const MAGENTA: &str = "\x1b[35m";
}

const fn level_color(level: Level) -> &'static str {
    match level {
        Level::Error => ansi::BOLD_RED,
        Level::Warn => ansi::YELLOW,
        Level::Info => ansi::GREEN,
        Level::Debug => ansi::BLUE,
        Level::Trace => ansi::MAGENTA,
    }
}

/// Appends the line of `record`, newline included, to `line`.
pub(crate) fn write_line(line: &mut String, record: &Record<'_>, style: Style) {
    // Writing to a `String` cannot fail, and every `Display` used here is infallible.
    let _ = try_write_line(line, record, style);
}

fn try_write_line(line: &mut String, record: &Record<'_>, style: Style) -> fmt::Result {
    let (dim, level_color, reset) = match style {
        Style::Plain => ("", "", ""),
        Style::Colored => (ansi::DIM, level_color(record.level), ansi::RESET),
    };
    writeln!(
        line,
        "{dim}{timestamp}{reset} {level_color}{level:<LEVEL_COLUMN_WIDTH$}{reset} \
         {dim}[{thread}] {module}:{reset} {message}",
        timestamp = record.timestamp,
        level = record.level.as_str(),
        thread = record.thread,
        module = record.module_path,
        message = record.message,
    )
}

#[cfg(test)]
mod tests {
    use super::super::record::ThreadLabel;
    use super::super::timestamp::UtcTimestamp;
    use super::*;

    /// 2026-12-08T10:15:32.123Z.
    const TEST_UNIX_MILLIS: u64 = 1_796_724_932_123;

    fn record(level: Level, thread: ThreadLabel<'static>) -> Record<'static> {
        Record {
            level,
            module_path: "fresnel_render::pipeline",
            timestamp: UtcTimestamp::from_unix_millis(TEST_UNIX_MILLIS),
            thread,
            message: "atlas reloaded",
        }
    }

    fn line_of(record: &Record<'_>, style: Style) -> String {
        let mut line = String::new();
        write_line(&mut line, record, style);
        line
    }

    #[test]
    fn plain_line_has_timestamp_level_thread_module_and_message() {
        let line = line_of(
            &record(Level::Warn, ThreadLabel::Named("main")),
            Style::Plain,
        );
        assert_eq!(
            line,
            "2026-12-08T10:15:32.123Z WARN  [main] fresnel_render::pipeline: atlas reloaded\n"
        );
    }

    #[test]
    fn level_column_is_aligned_for_every_level() {
        let message_column = |level| {
            line_of(&record(level, ThreadLabel::Named("main")), Style::Plain)
                .find('[')
                .expect("line has a thread column")
        };
        let reference = message_column(Level::Error);
        for level in [Level::Warn, Level::Info, Level::Debug, Level::Trace] {
            assert_eq!(message_column(level), reference, "{level:?} is misaligned");
        }
    }

    #[test]
    fn unnamed_thread_is_labelled_by_id() {
        let id = std::thread::current().id();
        let line = line_of(&record(Level::Info, ThreadLabel::Unnamed(id)), Style::Plain);
        assert!(line.contains(&format!("[{id:?}]")), "{line}");
    }

    #[test]
    fn colored_line_wraps_the_level_in_its_color() {
        let line = line_of(
            &record(Level::Error, ThreadLabel::Named("main")),
            Style::Colored,
        );
        assert!(
            line.contains(&format!("{}ERROR{}", ansi::BOLD_RED, ansi::RESET)),
            "{line:?}"
        );
        assert!(line.ends_with(" atlas reloaded\n"), "{line:?}");
    }

    #[test]
    fn colored_line_has_the_same_text_as_the_plain_line() {
        let record = record(Level::Info, ThreadLabel::Named("main"));
        let colored = line_of(&record, Style::Colored);
        let stripped = [ansi::RESET, ansi::DIM, level_color(Level::Info)]
            .iter()
            .fold(colored, |line, escape| line.replace(escape, ""));
        assert_eq!(stripped, line_of(&record, Style::Plain));
    }
}
