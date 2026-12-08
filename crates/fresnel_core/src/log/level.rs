//! Severity levels and level filters.

/// Severity of a log record, from the most to the least severe.
///
/// Guidelines (see `docs/process/coding-conventions.md`): `Error` when something failed, `Warn` when the
/// engine is degraded but keeps working, `Info` for lifecycle events, `Debug` and `Trace` for development.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Level {
    /// Something failed.
    Error = 1,
    /// Degraded but still working.
    Warn,
    /// Lifecycle events.
    Info,
    /// Development details.
    Debug,
    /// Very verbose development details.
    Trace,
}

impl Level {
    /// Upper-case name of the level, as written in log lines.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
            Self::Trace => "TRACE",
        }
    }
}

/// The most verbose level let through by a filter, or `Off` to let nothing through.
///
/// Ordered by verbosity: `Off < Error < Warn < Info < Debug < Trace`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum LevelFilter {
    /// No record passes.
    Off = 0,
    /// Only [`Level::Error`].
    Error = Level::Error as u8,
    /// [`Level::Warn`] and more severe.
    Warn = Level::Warn as u8,
    /// [`Level::Info`] and more severe.
    Info = Level::Info as u8,
    /// [`Level::Debug`] and more severe.
    Debug = Level::Debug as u8,
    /// Every record passes.
    Trace = Level::Trace as u8,
}

/// Names accepted in filter directives, matched case-insensitively.
const LEVEL_FILTER_NAMES: [(&str, LevelFilter); 6] = [
    ("off", LevelFilter::Off),
    ("error", LevelFilter::Error),
    ("warn", LevelFilter::Warn),
    ("info", LevelFilter::Info),
    ("debug", LevelFilter::Debug),
    ("trace", LevelFilter::Trace),
];

impl LevelFilter {
    /// Whether a record of `level` passes this filter.
    #[must_use]
    pub const fn allows(self, level: Level) -> bool {
        level as u8 <= self as u8
    }

    /// Parses a level name (`off`, `error`, `warn`, `info`, `debug`, `trace`), ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        LEVEL_FILTER_NAMES
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
            .map(|&(_, filter)| filter)
    }
}

/// Most verbose level compiled into the binary.
///
/// Debug builds keep every level. Release builds (without `debug_assertions`) compile `debug!` and `trace!`
/// calls out entirely: they cost nothing at runtime, whatever the runtime filter says.
pub const STATIC_MAX_LEVEL: LevelFilter = if cfg!(debug_assertions) {
    LevelFilter::Trace
} else {
    LevelFilter::Info
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_allows_its_level_and_more_severe_ones() {
        assert!(LevelFilter::Warn.allows(Level::Error));
        assert!(LevelFilter::Warn.allows(Level::Warn));
        assert!(!LevelFilter::Warn.allows(Level::Info));
        assert!(LevelFilter::Trace.allows(Level::Trace));
    }

    #[test]
    fn off_allows_nothing() {
        assert!(!LevelFilter::Off.allows(Level::Error));
    }

    #[test]
    fn level_names_parse_ignoring_case() {
        assert_eq!(LevelFilter::from_name("off"), Some(LevelFilter::Off));
        assert_eq!(LevelFilter::from_name("WARN"), Some(LevelFilter::Warn));
        assert_eq!(LevelFilter::from_name("Trace"), Some(LevelFilter::Trace));
    }

    #[test]
    fn unknown_level_name_is_rejected() {
        assert_eq!(LevelFilter::from_name("verbose"), None);
        assert_eq!(LevelFilter::from_name(""), None);
    }
}
