//! Runtime level filtering, global and per module.

use super::level::{Level, LevelFilter};
use crate::Error;

/// Environment variable read by [`Filter::from_env_or`].
pub const FILTER_ENV_VAR: &str = "FRESNEL_LOG";

/// Separator between the directives of a filter specification.
const DIRECTIVE_SEPARATOR: char = ',';
/// Separator between the module and the level of a directive.
const MODULE_LEVEL_SEPARATOR: char = '=';
/// Separator between the segments of a Rust module path.
const MODULE_PATH_SEPARATOR: &str = "::";

/// Decides which records are emitted, from a default level and per-module overrides.
///
/// A module override applies to the module and all its submodules; when several overrides match, the one
/// with the longest module path wins. `fresnel_render=debug` matches `fresnel_render` and
/// `fresnel_render::pipeline`, but not `fresnel_render_extra`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    default: LevelFilter,
    /// Sorted by decreasing module path length, so the first match is the most specific one.
    overrides: Vec<ModuleOverride>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ModuleOverride {
    module: String,
    level: LevelFilter,
}

impl Filter {
    /// Creates a filter applying `default` to every module.
    #[must_use]
    pub const fn new(default: LevelFilter) -> Self {
        Self {
            default,
            overrides: Vec::new(),
        }
    }

    /// Returns this filter with `level` applied to `module` and its submodules, replacing any previous
    /// override of the same module.
    #[must_use]
    pub fn with_module(mut self, module: impl Into<String>, level: LevelFilter) -> Self {
        let module = module.into();
        self.overrides.retain(|existing| existing.module != module);
        let position = self
            .overrides
            .partition_point(|existing| existing.module.len() >= module.len());
        self.overrides
            .insert(position, ModuleOverride { module, level });
        self
    }

    /// Parses a specification such as `info,fresnel_render=debug,fresnel_ecs::query=trace`.
    ///
    /// Directives are separated by commas. A bare level sets the default; `module=level` overrides a module.
    /// When the same target appears twice, the last directive wins. Unspecified default: `info`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidLogFilter`] if a directive has an empty module or an unknown level.
    pub fn parse(spec: &str) -> Result<Self, Error> {
        spec.split(DIRECTIVE_SEPARATOR)
            .map(str::trim)
            .filter(|directive| !directive.is_empty())
            .try_fold(Self::default(), |filter, directive| {
                let invalid = || Error::InvalidLogFilter {
                    directive: directive.to_owned(),
                };
                match directive.split_once(MODULE_LEVEL_SEPARATOR) {
                    None => {
                        let default = LevelFilter::from_name(directive).ok_or_else(invalid)?;
                        Ok(Self { default, ..filter })
                    }
                    Some((module, level)) => {
                        let module = module.trim();
                        if module.is_empty() {
                            return Err(invalid());
                        }
                        let level = LevelFilter::from_name(level.trim()).ok_or_else(invalid)?;
                        Ok(filter.with_module(module, level))
                    }
                }
            })
    }

    /// Reads the filter from the `FRESNEL_LOG` environment variable, or returns `default` when it is unset.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidLogFilter`] if the variable is set but is not valid Unicode or not a valid
    /// specification (see [`Filter::parse`]).
    pub fn from_env_or(default: Self) -> Result<Self, Error> {
        match std::env::var(FILTER_ENV_VAR) {
            Ok(spec) => Self::parse(&spec),
            Err(std::env::VarError::NotPresent) => Ok(default),
            Err(std::env::VarError::NotUnicode(spec)) => Err(Error::InvalidLogFilter {
                directive: spec.to_string_lossy().into_owned(),
            }),
        }
    }

    /// Level applied to records coming from `module_path`.
    #[must_use]
    pub fn level_for(&self, module_path: &str) -> LevelFilter {
        self.overrides
            .iter()
            .find(|candidate| is_same_or_submodule(module_path, &candidate.module))
            .map_or(self.default, |candidate| candidate.level)
    }

    /// Whether a record of `level` coming from `module_path` is emitted.
    #[must_use]
    pub fn is_enabled(&self, level: Level, module_path: &str) -> bool {
        self.level_for(module_path).allows(level)
    }

    /// Most verbose level any module can emit with this filter.
    #[must_use]
    pub fn max_level(&self) -> LevelFilter {
        self.overrides
            .iter()
            .map(|candidate| candidate.level)
            .fold(self.default, Ord::max)
    }
}

impl Default for Filter {
    /// Lets `info` and more severe records through, for every module.
    fn default() -> Self {
        Self::new(LevelFilter::Info)
    }
}

/// Whether `module_path` is `module` itself or one of its submodules.
fn is_same_or_submodule(module_path: &str, module: &str) -> bool {
    module_path
        .strip_prefix(module)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(MODULE_PATH_SEPARATOR))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(spec: &str) -> Filter {
        Filter::parse(spec).expect("test specification is valid")
    }

    #[test]
    fn default_level_applies_to_every_module() {
        let filter = Filter::new(LevelFilter::Warn);
        assert!(filter.is_enabled(Level::Warn, "fresnel_render"));
        assert!(!filter.is_enabled(Level::Info, "fresnel_render::pipeline"));
    }

    #[test]
    fn module_override_applies_to_submodules() {
        let filter =
            Filter::new(LevelFilter::Warn).with_module("fresnel_render", LevelFilter::Debug);
        assert!(filter.is_enabled(Level::Debug, "fresnel_render"));
        assert!(filter.is_enabled(Level::Debug, "fresnel_render::pipeline"));
        assert!(!filter.is_enabled(Level::Debug, "fresnel_ecs"));
    }

    #[test]
    fn module_override_respects_path_segment_boundaries() {
        let filter =
            Filter::new(LevelFilter::Warn).with_module("fresnel_render", LevelFilter::Debug);
        assert_eq!(filter.level_for("fresnel_render_extra"), LevelFilter::Warn);
    }

    #[test]
    fn longest_matching_module_wins_whatever_the_insertion_order() {
        let filter = Filter::new(LevelFilter::Warn)
            .with_module("fresnel_ecs::query", LevelFilter::Trace)
            .with_module("fresnel_ecs", LevelFilter::Error);
        assert_eq!(
            filter.level_for("fresnel_ecs::query::iter"),
            LevelFilter::Trace
        );
        assert_eq!(filter.level_for("fresnel_ecs::storage"), LevelFilter::Error);
    }

    #[test]
    fn overriding_a_module_again_replaces_its_level() {
        let filter = Filter::new(LevelFilter::Warn)
            .with_module("fresnel_ecs", LevelFilter::Trace)
            .with_module("fresnel_ecs", LevelFilter::Off);
        assert_eq!(filter.level_for("fresnel_ecs"), LevelFilter::Off);
    }

    #[test]
    fn parse_reads_default_and_module_overrides() {
        let expected = Filter::new(LevelFilter::Warn)
            .with_module("fresnel_render", LevelFilter::Debug)
            .with_module("fresnel_ecs::query", LevelFilter::Trace);
        assert_eq!(
            parsed("warn, fresnel_render = debug ,fresnel_ecs::query=TRACE"),
            expected
        );
    }

    #[test]
    fn parse_without_default_keeps_info() {
        assert_eq!(
            parsed("fresnel_ecs=trace").level_for("fresnel_audio"),
            LevelFilter::Info
        );
        assert_eq!(parsed(""), Filter::default());
    }

    #[test]
    fn parse_keeps_the_last_directive_for_a_target() {
        assert_eq!(parsed("error,trace").level_for("any"), LevelFilter::Trace);
        assert_eq!(parsed("a=error,a=debug").level_for("a"), LevelFilter::Debug);
    }

    #[test]
    fn parse_rejects_invalid_directives() {
        for spec in [
            "verbose",
            "fresnel_render",
            "=debug",
            "fresnel_render=",
            "a=loud",
        ] {
            let error = Filter::parse(spec).expect_err("specification is invalid");
            assert!(
                matches!(error, Error::InvalidLogFilter { .. }),
                "unexpected error for `{spec}`: {error}"
            );
        }
    }

    #[test]
    fn max_level_is_the_most_verbose_of_default_and_overrides() {
        assert_eq!(parsed("warn").max_level(), LevelFilter::Warn);
        assert_eq!(parsed("warn,a=trace,b=off").max_level(), LevelFilter::Trace);
        assert_eq!(parsed("debug,a=off").max_level(), LevelFilter::Debug);
    }
}
