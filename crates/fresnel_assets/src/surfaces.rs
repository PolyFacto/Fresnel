//! The surfaces a game's courses are made of (ADR 0056): the names collision faces may carry, listed in a data file
//! of the game's content.

use std::collections::HashSet;
use std::fmt;

use serde::Deserialize;

use crate::{Asset, ron_syntax};

/// The game's surfaces (felt, wood, stone, sand, ice…): what each face of its collision geometry is made of.
///
/// Read from a RON file of the game's content, `physics/surfaces.ron` by convention:
///
/// ```ron
/// // The game's surfaces (docs/asset-pipeline.md#collision).
/// Surfaces(["felt", "wood", "stone"])
/// ```
///
/// A face of a model's collision takes the surface its material names, up to the first dot (`felt.dark` is felt):
/// `fresnel_tools render` refuses a model whose collided faces carry a surface the list does not hold. Each name
/// follows [`Surfaces::is_valid_name`], and appears once.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surfaces(Vec<String>);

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
        &self.0
    }

    /// Whether the game lists the surface `name`.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.0.iter().any(|listed| listed == name)
    }

    /// Checks that the list holds surfaces, each valid and once.
    fn check(&self) -> Result<(), SurfacesProblem> {
        if self.0.is_empty() {
            return Err(SurfacesProblem::NoSurface);
        }
        let mut seen = HashSet::new();
        for name in &self.0 {
            if !Self::is_valid_name(name) {
                return Err(SurfacesProblem::InvalidName { name: name.clone() });
            }
            if !seen.insert(name.as_str()) {
                return Err(SurfacesProblem::Duplicate { name: name.clone() });
            }
        }
        Ok(())
    }
}

/// The list is read from its RON text, then checked.
impl Asset for Surfaces {
    type Error = SurfacesProblem;

    fn decode(bytes: &[u8]) -> Result<Self, SurfacesProblem> {
        let surfaces: Self = ron::de::from_bytes(bytes).map_err(|error| {
            let (line, column, message) = ron_syntax::locate(&error);
            SurfacesProblem::Syntax {
                line,
                column,
                message,
            }
        })?;
        surfaces.check()?;
        Ok(surfaces)
    }
}

/// Why a list of surfaces is not valid.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SurfacesProblem {
    /// The text is not RON, or not a list of names.
    Syntax {
        /// Line of the problem, from 1.
        line: usize,
        /// Column of the problem, from 1.
        column: usize,
        /// What is wrong.
        message: String,
    },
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
}

impl fmt::Display for SurfacesProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax {
                line,
                column,
                message,
            } => write!(f, "line {line}, column {column}: {message}"),
            Self::NoSurface => write!(f, "no surface listed, expected at least one"),
            Self::InvalidName { name } => write!(
                f,
                "surface `{name}`: names hold lowercase letters, digits, `_` and `-` only"
            ),
            Self::Duplicate { name } => write!(f, "surface `{name}` is listed twice"),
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

    #[test]
    fn a_list_reads_in_its_order() {
        let surfaces = decode("// The game's.\nSurfaces([\"felt\", \"wood\", \"ice-2\"])")
            .expect("the list is valid");
        assert_eq!(surfaces.names(), ["felt", "wood", "ice-2"]);
        assert!(surfaces.contains("wood"));
        assert!(!surfaces.contains("sand"));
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
            decode("Surfaces([\"felt\", \"Wood\"])"),
            Err(SurfacesProblem::InvalidName {
                name: "Wood".to_owned()
            })
        );
        assert_eq!(
            decode("Surfaces([\"felt\", \"wood\", \"felt\"])"),
            Err(SurfacesProblem::Duplicate {
                name: "felt".to_owned()
            })
        );
        match decode("Surfaces(\n    [\"felt\", 3],\n)") {
            Err(SurfacesProblem::Syntax { line, .. }) => assert_eq!(line, 2),
            other => panic!("expected a syntax problem, got {other:?}"),
        }
    }
}
