//! How a placed entity is turned about Z: a whole number of quarter turns, exactly (ADR 0057).

use std::f32::consts::{FRAC_PI_2, PI};
use std::fmt;

use fresnel_assets::{SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext};
use fresnel_core::math::Vec3;
use fresnel_ecs::Component;
use serde::{Deserialize, Serialize};

/// Quarter turns in a whole turn.
const QUARTERS: u8 = 4;
/// Where a model's front faces once turned by 0, 1, 2 and 3 quarter turns, as a compass heading in radians
/// (0 faces +Y, π/2 faces +X): a model faces -Y in its file (heading π), and turning it counterclockwise lowers
/// its heading.
const HEADINGS: [f32; QUARTERS as usize] = [PI, FRAC_PI_2, 0.0, PI + FRAC_PI_2];

/// How an entity's model is turned about Z, a component of the simulation: 0 to 3 quarter turns,
/// counterclockwise seen from above (Blender's top view), about the entity's
/// [`Position`](crate::Position).
///
/// It places a piece of a course, turned as its kit allows, exactly: a quarter turn swaps and negates
/// coordinates, without rounding. The collision of the piece turns with it, and its sprite is drawn from the
/// direction its turned model faces ([`heading`](Self::heading)).
///
/// Written in scene files as the number of quarter turns, `Turn: 1`; anything but 0 to 3 is refused.
///
/// ```
/// use fresnel_app::Turn;
/// use fresnel_core::math::Vec3;
///
/// let quarter = Turn::new(1);
/// assert_eq!(quarter.apply(Vec3::new(1.0, 2.0, 3.0)), Vec3::new(-2.0, 1.0, 3.0));
/// assert_eq!(Turn::new(5), quarter);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Turn(u8);

impl Component for Turn {}

impl Turn {
    /// `quarter_turns` quarter turns counterclockwise, whole turns left out: 5 is 1.
    #[must_use]
    pub const fn new(quarter_turns: u8) -> Self {
        Self(quarter_turns % QUARTERS)
    }

    /// Its quarter turns, from 0 to 3.
    #[must_use]
    pub const fn quarter_turns(self) -> u8 {
        self.0
    }

    /// `point`, in the model's space, turned: exactly, coordinates swapped and negated.
    #[must_use]
    pub fn apply(self, point: Vec3) -> Vec3 {
        let Vec3 { x, y, z } = point;
        match self.0 {
            0 => point,
            1 => Vec3::new(-y, x, z),
            2 => Vec3::new(-x, -y, z),
            _ => Vec3::new(y, -x, z),
        }
    }

    /// Where the turned model's front faces, as a compass heading in radians (0 faces +Y, π/2 faces +X), from 0
    /// to 2π: a model faces -Y in its file, so π unturned. An animated sprite is drawn from the direction it was
    /// rendered from nearest this heading.
    #[must_use]
    pub fn heading(self) -> f32 {
        HEADINGS[usize::from(self.0)]
    }
}

impl TryFrom<u8> for Turn {
    type Error = TurnOutOfRange;

    fn try_from(quarter_turns: u8) -> Result<Self, TurnOutOfRange> {
        if quarter_turns < QUARTERS {
            Ok(Self(quarter_turns))
        } else {
            Err(TurnOutOfRange(quarter_turns))
        }
    }
}

impl From<Turn> for u8 {
    fn from(turn: Turn) -> Self {
        turn.0
    }
}

/// A number of quarter turns written for a [`Turn`] beyond 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnOutOfRange(u8);

impl fmt::Display for TurnOutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a turn of {} quarter turns, expected 0 to 3", self.0)
    }
}

impl std::error::Error for TurnOutOfRange {}

/// Written in scene files as its quarter turns: `Turn: 1`.
impl SceneComponent for Turn {
    const NAME: &'static str = "Turn";
    type Saved = Self;

    fn from_saved(saved: Self, _: &mut SceneLoadContext<'_>) -> Self {
        saved
    }

    fn to_saved(&self, _: &SceneSaveContext<'_>) -> Result<Self, SaveProblem> {
        Ok(*self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_turn_is_counterclockwise_seen_from_above() {
        let east = Vec3::new(1.0, 0.0, 0.5);
        let turned: Vec<_> = (0..4).map(|turns| Turn::new(turns).apply(east)).collect();
        assert_eq!(
            turned,
            [
                east,
                Vec3::new(0.0, 1.0, 0.5),
                Vec3::new(-1.0, 0.0, 0.5),
                Vec3::new(0.0, -1.0, 0.5),
            ]
        );
    }

    #[test]
    fn turns_are_exact_and_add_up() {
        let point = Vec3::new(0.1, -0.7, 0.3);
        for turns in 0..4 {
            let turn = Turn::new(turns);
            let back = Turn::new(QUARTERS - turns);
            assert_eq!(back.apply(turn.apply(point)), point, "{turns}");
        }
    }

    #[test]
    fn the_heading_is_where_the_turned_front_faces() {
        // The model's front, -Y, turned, compared with the heading's direction: (sin, cos), 0 facing +Y.
        let front = Vec3::NEG_Y;
        for turns in 0..4 {
            let turn = Turn::new(turns);
            let facing = turn.apply(front);
            let heading = turn.heading();
            assert!((heading.sin() - facing.x).abs() < 1e-6, "{turns}");
            assert!((heading.cos() - facing.y).abs() < 1e-6, "{turns}");
        }
    }

    #[test]
    fn files_hold_zero_to_three_quarter_turns() {
        assert_eq!(ron::from_str::<Turn>("3"), Ok(Turn::new(3)));
        let refused = ron::from_str::<Turn>("4").expect_err("4 is refused");
        assert!(refused.to_string().contains("expected 0 to 3"), "{refused}");
        assert_eq!(ron::to_string(&Turn::new(2)).as_deref(), Ok("2"));
    }
}
