//! The surfaces a game's courses are made of (ADR 0056): the names collision faces may carry, and how each one
//! holds a rolling ball, listed in a data file of the game's content.

use std::collections::HashSet;
use std::fmt;

use serde::Deserialize;

use crate::{Asset, OutOfRange, RonProblem, ValueRange, check_ranges, decode_ron};

/// How a surface holds a ball: the physics' values of one of the game's [`Surfaces`]. Coefficients, without unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceValues {
    /// Coefficient of sliding friction: how hard the surface brakes a ball skidding on it, and turns its skid
    /// into a roll. 0 is ice.
    pub sliding_friction: f32,
    /// Coefficient of rolling resistance: the force slowing a ball rolling on it, as a share of its weight (a
    /// rolling ball takes 5/7 of a force in speed: 0.07 slows it by 0.49 m/s² on the flat). A slope steeper than
    /// it (its rise over its run) keeps a ball rolling down; a gentler one holds it at rest.
    pub rolling_resistance: f32,
    /// Coefficient of restitution: the share of its speed into the surface a ball keeps when it bounces off,
    /// from 0 (it stops dead) to 1 (it bounces back as fast).
    pub restitution: f32,
}

/// The game's surfaces (felt, wood, stone, sand, ice…): what each face of its collision geometry is made of, and
/// the values the physics gives each.
///
/// Read from a RON file of the game's content, `physics/surfaces.ron` by convention:
///
/// ```ron
/// // The game's surfaces (docs/asset-pipeline.md#collision).
/// Surfaces([
///     (name: "felt", sliding_friction: 0.2, rolling_resistance: 0.06, restitution: 0.3),
///     (name: "wood", sliding_friction: 0.3, rolling_resistance: 0.03, restitution: 0.7),
/// ])
/// ```
///
/// A face of a model's collision takes the surface its material names, up to the first dot (`felt.dark` is felt):
/// `fresnel_tools render` refuses a model whose collided faces carry a surface the list does not hold. Each name
/// follows [`Surfaces::is_valid_name`], and appears once; every value is given, and in its range
/// ([`SurfaceValues`]). A field the file does not know is refused, so that a misspelled one is not ignored.
#[derive(Clone, Debug, PartialEq)]
pub struct Surfaces {
    /// The names, in the file's order.
    names: Vec<String>,
    /// The values of each name, at its index.
    values: Vec<SurfaceValues>,
}

/// A surface as its file writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SurfaceEntry {
    name: String,
    sliding_friction: f32,
    rolling_resistance: f32,
    restitution: f32,
}

/// The file: its surfaces, in order.
#[derive(Deserialize)]
#[serde(rename = "Surfaces")]
struct SurfacesFile(Vec<SurfaceEntry>);

impl Surfaces {
    /// Whether `name` can name a surface: one or more lowercase letters, digits, `_` and `-`. Material names are
    /// cut at their first dot, and the same name must reach the game on every platform.
    #[must_use]
    pub fn is_valid_name(name: &str) -> bool {
        !name.is_empty()
            && name.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte)
            })
    }

    /// The surfaces, in the file's order.
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Whether the game lists the surface `name`.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.values(name).is_some()
    }

    /// The values of the surface `name`, if the game lists it.
    #[must_use]
    pub fn values(&self, name: &str) -> Option<SurfaceValues> {
        let index = self.names.iter().position(|listed| listed == name)?;
        Some(self.values[index])
    }

    /// The surfaces of `file`, once checked: at least one, each valid and once, its values in their ranges.
    fn from_file(SurfacesFile(entries): SurfacesFile) -> Result<Self, SurfacesProblem> {
        if entries.is_empty() {
            return Err(SurfacesProblem::NoSurface);
        }
        let mut seen = HashSet::new();
        for entry in &entries {
            if !Self::is_valid_name(&entry.name) {
                return Err(SurfacesProblem::InvalidName {
                    name: entry.name.clone(),
                });
            }
            if !seen.insert(entry.name.as_str()) {
                return Err(SurfacesProblem::Duplicate {
                    name: entry.name.clone(),
                });
            }
            entry.check_values()?;
        }
        let (names, values) = entries
            .into_iter()
            .map(|entry| {
                let values = SurfaceValues {
                    sliding_friction: entry.sliding_friction,
                    rolling_resistance: entry.rolling_resistance,
                    restitution: entry.restitution,
                };
                (entry.name, values)
            })
            .unzip();
        Ok(Self { names, values })
    }
}

impl SurfaceEntry {
    /// Checks that each value lies in its range.
    fn check_values(&self) -> Result<(), SurfacesProblem> {
        check_ranges(&[
            (
                "sliding_friction",
                self.sliding_friction,
                ValueRange::NotNegative,
            ),
            (
                "rolling_resistance",
                self.rolling_resistance,
                ValueRange::NotNegative,
            ),
            ("restitution", self.restitution, ValueRange::Unit),
        ])
        .map_err(|problem| SurfacesProblem::OutOfRange {
            name: self.name.clone(),
            problem,
        })
    }
}

/// The list is read from its RON text, then checked.
impl Asset for Surfaces {
    type Error = SurfacesProblem;

    fn decode(bytes: &[u8]) -> Result<Self, SurfacesProblem> {
        Self::from_file(decode_ron(bytes).map_err(SurfacesProblem::Syntax)?)
    }
}

/// Why a list of surfaces is not valid.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SurfacesProblem {
    /// The text is not RON, or not a list of surfaces with their values, or names a field a surface does not
    /// have.
    Syntax(RonProblem),
    /// The list is empty.
    NoSurface,
    /// A name breaks [`Surfaces::is_valid_name`].
    InvalidName {
        /// The name.
        name: String,
    },
    /// A surface is listed twice.
    Duplicate {
        /// Its name.
        name: String,
    },
    /// A value of a surface lies out of its range.
    OutOfRange {
        /// The surface's name.
        name: String,
        /// The value, and its range.
        problem: OutOfRange,
    },
}

impl fmt::Display for SurfacesProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(problem) => write!(f, "{problem}"),
            Self::NoSurface => write!(f, "no surface listed, expected at least one"),
            Self::InvalidName { name } => write!(
                f,
                "surface `{name}`: names hold lowercase letters, digits, `_` and `-` only"
            ),
            Self::Duplicate { name } => write!(f, "surface `{name}` is listed twice"),
            Self::OutOfRange { name, problem } => write!(f, "surface `{name}`: {problem}"),
        }
    }
}

impl std::error::Error for SurfacesProblem {}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(text: &str) -> Result<Surfaces, SurfacesProblem> {
        Surfaces::decode(text.as_bytes())
    }

    /// A list of surfaces named `names`, each with the same valid values.
    fn listing(names: &[&str]) -> String {
        let entries: Vec<String> = names
            .iter()
            .map(|name| {
                format!(
                    "(name: \"{name}\", sliding_friction: 0.2, rolling_resistance: 0.05, restitution: 0.5)"
                )
            })
            .collect();
        format!("Surfaces([{}])", entries.join(", "))
    }

    #[test]
    fn a_list_reads_in_its_order_with_its_values() {
        let surfaces = decode(
            "// The game's.\nSurfaces([\n\
             (name: \"felt\", sliding_friction: 0.2, rolling_resistance: 0.06, restitution: 0.3),\n\
             (name: \"ice-2\", sliding_friction: 0.0, rolling_resistance: 0.0, restitution: 1.0),\n\
             ])",
        )
        .expect("the list is valid");
        assert_eq!(surfaces.names(), ["felt", "ice-2"]);
        assert!(surfaces.contains("ice-2"));
        assert!(!surfaces.contains("sand"));
        assert_eq!(
            surfaces.values("felt"),
            Some(SurfaceValues {
                sliding_friction: 0.2,
                rolling_resistance: 0.06,
                restitution: 0.3,
            })
        );
        assert_eq!(surfaces.values("sand"), None);
    }

    #[test]
    fn names_are_lowercase_letters_digits_underscores_and_dashes() {
        for name in ["felt", "ice_2", "x-y"] {
            assert!(Surfaces::is_valid_name(name), "{name}");
        }
        for name in ["", "Felt", "felt.dark", "felt dark", "été"] {
            assert!(!Surfaces::is_valid_name(name), "{name}");
        }
    }

    #[test]
    fn mistakes_are_named() {
        assert_eq!(decode("Surfaces([])"), Err(SurfacesProblem::NoSurface));
        assert_eq!(
            decode(&listing(&["felt", "Wood"])),
            Err(SurfacesProblem::InvalidName {
                name: "Wood".to_owned()
            })
        );
        assert_eq!(
            decode(&listing(&["felt", "wood", "felt"])),
            Err(SurfacesProblem::Duplicate {
                name: "felt".to_owned()
            })
        );
        match decode("Surfaces(\n    [\"felt\"],\n)") {
            Err(SurfacesProblem::Syntax(problem)) => assert_eq!(problem.line, 2),
            other => panic!("expected a syntax problem, got {other:?}"),
        }
    }

    #[test]
    fn unknown_and_missing_fields_are_refused() {
        let misspelled = "Surfaces([(name: \"felt\", sliding_friction: 0.2, rolling_resistence: 0.05, \
                          rolling_resistance: 0.05, restitution: 0.5)])";
        let missing = "Surfaces([(name: \"felt\", sliding_friction: 0.2, restitution: 0.5)])";
        for text in [misspelled, missing] {
            assert!(
                matches!(decode(text), Err(SurfacesProblem::Syntax(_))),
                "{text}"
            );
        }
    }

    #[test]
    fn values_out_of_range_are_refused() {
        let bouncy = "Surfaces([(name: \"felt\", sliding_friction: 0.2, rolling_resistance: 0.05, \
                      restitution: 1.5)])";
        assert_eq!(
            decode(bouncy),
            Err(SurfacesProblem::OutOfRange {
                name: "felt".to_owned(),
                problem: OutOfRange {
                    field: "restitution",
                    range: ValueRange::Unit,
                },
            })
        );
        let pushing = "Surfaces([(name: \"felt\", sliding_friction: -0.1, rolling_resistance: 0.05, \
                       restitution: 0.5)])";
        assert_eq!(
            decode(pushing),
            Err(SurfacesProblem::OutOfRange {
                name: "felt".to_owned(),
                problem: OutOfRange {
                    field: "sliding_friction",
                    range: ValueRange::NotNegative,
                },
            })
        );
    }
}
