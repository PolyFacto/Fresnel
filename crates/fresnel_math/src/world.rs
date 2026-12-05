//! Positions in world space and in screen space.

use std::ops::{Add, AddAssign, Sub, SubAssign};

use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// A position in world space: `x` and `y` on the ground plane, `z` the height above it, in
/// tiles.
///
/// It is kept apart from [`ScreenPos`] so that the two spaces cannot be mixed up. A displacement
/// is a plain [`Vec3`]: adding one to a position gives a position, and the difference of two
/// positions is a displacement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorldPos(pub Vec3);

impl WorldPos {
    /// The origin of the world.
    pub const ZERO: Self = Self(Vec3::ZERO);

    /// Creates a position from its coordinates, in tiles.
    #[inline]
    #[must_use]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self(Vec3::new(x, y, z))
    }
}

impl Add<Vec3> for WorldPos {
    type Output = Self;

    #[inline]
    fn add(self, displacement: Vec3) -> Self {
        Self(self.0 + displacement)
    }
}

impl AddAssign<Vec3> for WorldPos {
    #[inline]
    fn add_assign(&mut self, displacement: Vec3) {
        self.0 += displacement;
    }
}

impl Sub<Vec3> for WorldPos {
    type Output = Self;

    #[inline]
    fn sub(self, displacement: Vec3) -> Self {
        Self(self.0 - displacement)
    }
}

impl SubAssign<Vec3> for WorldPos {
    #[inline]
    fn sub_assign(&mut self, displacement: Vec3) {
        self.0 -= displacement;
    }
}

impl Sub for WorldPos {
    type Output = Vec3;

    /// The displacement that goes from `other` to `self`.
    #[inline]
    fn sub(self, other: Self) -> Vec3 {
        self.0 - other.0
    }
}

/// A position on the screen, in pixels, with `x` to the right and `y` down.
///
/// It is given by [`IsoProjection::to_screen`](crate::IsoProjection::to_screen), before the
/// camera is applied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ScreenPos(pub Vec2);

impl ScreenPos {
    /// Creates a position from its coordinates, in pixels.
    #[inline]
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self(Vec2::new(x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displacement_moves_position() {
        let mut position = WorldPos::new(1.0, 2.0, 3.0);
        position += Vec3::new(1.0, 0.0, -1.0);
        assert_eq!(position, WorldPos::new(2.0, 2.0, 2.0));
        position -= Vec3::X;
        assert_eq!(position, WorldPos::new(1.0, 2.0, 2.0));
        assert_eq!(position + Vec3::Z - Vec3::Y, WorldPos::new(1.0, 1.0, 3.0));
    }

    #[test]
    fn difference_of_positions_is_displacement() {
        let from = WorldPos::new(1.0, 2.0, 0.0);
        let to = WorldPos::new(4.0, 0.0, 1.0);
        assert_eq!(to - from, Vec3::new(3.0, -2.0, 1.0));
        assert_eq!(from + (to - from), to);
    }

    /// Writes `value` to the binary and text formats of the ECS, checks the text, and reads both
    /// back.
    fn assert_round_trip<T>(value: &T, text: &str)
    where
        T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug,
    {
        let bytes = postcard::to_stdvec(value).unwrap();
        assert_eq!(&postcard::from_bytes::<T>(&bytes).unwrap(), value);
        assert_eq!(ron::to_string(value).unwrap(), text);
        assert_eq!(&ron::from_str::<T>(text).unwrap(), value);
    }

    #[test]
    fn vectors_round_trip() {
        assert_round_trip(&Vec2::new(1.5, -2.0), "(1.5,-2.0)");
        assert_round_trip(&Vec3::new(1.5, -2.0, 3.0), "(1.5,-2.0,3.0)");
    }

    #[test]
    fn positions_round_trip_as_their_vector() {
        assert_round_trip(&WorldPos::new(1.5, -2.0, 3.0), "(1.5,-2.0,3.0)");
        assert_round_trip(&ScreenPos::new(16.0, -8.5), "(16.0,-8.5)");
    }

    #[test]
    fn position_takes_the_binary_size_of_its_coordinates() {
        let bytes = postcard::to_stdvec(&WorldPos::new(1.0, 2.0, 3.0)).unwrap();
        assert_eq!(bytes.len(), 3 * size_of::<f32>());
    }
}
