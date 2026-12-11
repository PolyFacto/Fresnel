//! The ball's tuning (ADR 0056): its size, the gravity it falls with, how finely its ticks are cut and when it
//! comes to rest, read from a data file of the game's content.

use std::fmt;
use std::num::NonZeroU32;

use fresnel_assets::{Asset, OutOfRange, RonProblem, ValueRange, check_ranges, decode_ron};
use serde::Deserialize;

/// The values of the game's ball, read from a RON file of its content, `physics/ball.ron` by convention:
///
/// ```ron
/// Ball(
///     radius_m: 0.02135,
///     gravity_m_per_s2: 9.81,
///     substeps: 4,
///     min_bounce_speed_m_per_s: 0.15,
///     rest_speed_m_per_s: 0.02,
///     rest_secs: 0.25,
/// )
/// ```
///
/// Every field is given, and a field the file does not know is refused, so that a misspelled one is not ignored.
/// The surfaces the ball rolls on have their own values, in the game's
/// [`Surfaces`](fresnel_assets::Surfaces).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename = "Ball", deny_unknown_fields)]
pub struct BallSettings {
    /// The ball's radius, in meters: 0.021 35 for a ball of the rules, 42.7 mm across.
    pub radius_m: f32,
    /// How fast the ball falls, in meters per second squared: 9.81 on Earth.
    pub gravity_m_per_s2: f32,
    /// How many steps each tick of the simulation is cut into: more follow the ball's path more closely, at a
    /// cost per step. Whatever their number, the ball never goes through a surface.
    pub substeps: NonZeroU32,
    /// Speed into a surface under which the ball no longer bounces off it but stays against it, in meters per
    /// second: the ball settles on the felt instead of hopping on it forever. Bounces at or above it are reported
    /// as contacts ([`BallEvent::Contact`](crate::BallEvent::Contact)).
    pub min_bounce_speed_m_per_s: f32,
    /// Speed under which a ball held by its surface is still, in meters per second.
    pub rest_speed_m_per_s: f32,
    /// How long a ball stays still before it comes to rest, in seconds: it then sleeps, its velocities exactly
    /// zero, until it is shot or pushed.
    pub rest_secs: f32,
}

/// The settings are read from their RON text, then checked.
impl Asset for BallSettings {
    type Error = BallSettingsProblem;

    fn decode(bytes: &[u8]) -> Result<Self, BallSettingsProblem> {
        let settings: Self = decode_ron(bytes).map_err(BallSettingsProblem::Syntax)?;
        check_ranges(&[
            ("radius_m", settings.radius_m, ValueRange::Positive),
            (
                "gravity_m_per_s2",
                settings.gravity_m_per_s2,
                ValueRange::NotNegative,
            ),
            (
                "min_bounce_speed_m_per_s",
                settings.min_bounce_speed_m_per_s,
                ValueRange::NotNegative,
            ),
            (
                "rest_speed_m_per_s",
                settings.rest_speed_m_per_s,
                ValueRange::NotNegative,
            ),
            ("rest_secs", settings.rest_secs, ValueRange::NotNegative),
        ])
        .map_err(BallSettingsProblem::OutOfRange)?;
        Ok(settings)
    }
}

/// Why the ball's settings are not valid.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BallSettingsProblem {
    /// The text is not RON, or misses a field, or names one the settings do not have, or gives no substep.
    Syntax(RonProblem),
    /// A value lies out of its range.
    OutOfRange(OutOfRange),
}

impl fmt::Display for BallSettingsProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(problem) => write!(f, "{problem}"),
            Self::OutOfRange(problem) => write!(f, "{problem}"),
        }
    }
}

impl std::error::Error for BallSettingsProblem {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings of a ball of the rules, as a file writes them, with `extra` written last.
    fn text(extra: &str) -> String {
        format!(
            "Ball(radius_m: 0.02135, gravity_m_per_s2: 9.81, substeps: 4, min_bounce_speed_m_per_s: 0.15, \
             rest_speed_m_per_s: 0.02, rest_secs: 0.25{extra})"
        )
    }

    fn decode(text: &str) -> Result<BallSettings, BallSettingsProblem> {
        BallSettings::decode(text.as_bytes())
    }

    #[test]
    fn settings_read_every_field() {
        let settings = decode(&text("")).expect("the settings are valid");
        assert_eq!(settings.radius_m, 0.021_35);
        assert_eq!(settings.substeps.get(), 4);
        assert_eq!(settings.rest_secs, 0.25);
    }

    #[test]
    fn unknown_fields_and_no_substep_are_refused() {
        assert!(matches!(
            decode(&text(", spin: 1.0")),
            Err(BallSettingsProblem::Syntax(_))
        ));
        let none = text("").replace("substeps: 4", "substeps: 0");
        assert!(matches!(decode(&none), Err(BallSettingsProblem::Syntax(_))));
    }

    #[test]
    fn values_out_of_range_are_named() {
        let flat = text("").replace("radius_m: 0.02135", "radius_m: 0.0");
        assert_eq!(
            decode(&flat),
            Err(BallSettingsProblem::OutOfRange(OutOfRange {
                field: "radius_m",
                range: ValueRange::Positive,
            }))
        );
    }
}
