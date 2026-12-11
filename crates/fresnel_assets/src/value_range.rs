//! The ranges the numbers of the game's data files lie in (a surface's coefficients, the ball's radius), and the
//! check that refuses a number out of its range, naming its field.

use std::fmt;

/// The values a number of a data file may take. A number that is not a number, or infinite, lies in none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueRange {
    /// More than 0: a length, a duration that must pass.
    Positive,
    /// 0 or more: a coefficient of friction, a speed.
    NotNegative,
    /// From 0 to 1: a share.
    Unit,
}

impl ValueRange {
    /// Whether `value` lies in the range.
    #[must_use]
    pub fn contains(self, value: f32) -> bool {
        match self {
            Self::Positive => value > 0.0 && value.is_finite(),
            Self::NotNegative => (0.0..=f32::MAX).contains(&value),
            Self::Unit => (0.0..=1.0).contains(&value),
        }
    }
}

impl fmt::Display for ValueRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Positive => write!(f, "more than 0"),
            Self::NotNegative => write!(f, "0 or more"),
            Self::Unit => write!(f, "from 0 to 1"),
        }
    }
}

/// A number of a data file out of its range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfRange {
    /// The number's field.
    pub field: &'static str,
    /// The values it may take.
    pub range: ValueRange,
}

impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` must be {}", self.field, self.range)
    }
}

impl std::error::Error for OutOfRange {}

/// Checks that each of `values`, a field's name, its number and its range, lies in its range.
///
/// # Errors
///
/// The first number out of its range, in the order of `values`.
pub fn check_ranges(values: &[(&'static str, f32, ValueRange)]) -> Result<(), OutOfRange> {
    match values
        .iter()
        .find(|&&(_, value, range)| !range.contains(value))
    {
        Some(&(field, _, range)) => Err(OutOfRange { field, range }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_hold_their_values_and_never_a_nan_or_an_infinity() {
        let cases = [
            (ValueRange::Positive, [0.1, f32::MAX], [0.0, -1.0]),
            (
                ValueRange::NotNegative,
                [0.0, 3.0],
                [-0.1, -f32::MIN_POSITIVE],
            ),
            (ValueRange::Unit, [0.0, 1.0], [1.01, -0.01]),
        ];
        for (range, inside, outside) in cases {
            for value in inside {
                assert!(range.contains(value), "{value} in {range}");
            }
            for value in outside.into_iter().chain([f32::NAN, f32::INFINITY]) {
                assert!(!range.contains(value), "{value} not in {range}");
            }
        }
    }

    #[test]
    fn the_first_number_out_of_range_is_named() {
        let values = [
            ("radius_m", 0.02, ValueRange::Positive),
            ("restitution", 1.5, ValueRange::Unit),
            ("friction", -1.0, ValueRange::NotNegative),
        ];
        let problem = check_ranges(&values).expect_err("two are out of range");
        assert_eq!(
            problem,
            OutOfRange {
                field: "restitution",
                range: ValueRange::Unit
            }
        );
        assert_eq!(problem.to_string(), "`restitution` must be from 0 to 1");
        assert_eq!(check_ranges(&values[..1]), Ok(()));
    }
}
