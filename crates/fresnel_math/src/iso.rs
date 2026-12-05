//! Isometric projection from world space to screen space.

use glam::{Vec2, Vec3};

use crate::world::{ScreenPos, WorldPos};

/// Isometric projection from world space to screen space, set up by each game for its art.
///
/// A tile of the ground projects to a diamond `tile_size_px` wide and high, and one unit of
/// height raises a point by `height_px_per_unit` pixels. `+x` goes down and to the right on the
/// screen, `+y` down and to the left, and `+z` up. The origin of the world projects to the
/// origin of the screen.
///
/// The points that project to the same pixel lie on a line, the view direction. [`depth`] tells
/// which of them is in front.
///
/// [`depth`]: IsoProjection::depth
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsoProjection {
    /// Half the width and half the height of a tile, in pixels.
    half_tile_px: Vec2,
    /// Pixels by which one unit of height raises a point.
    height_px_per_unit: f32,
    /// Unit vector that points from the scene towards the camera.
    towards_camera: Vec3,
}

impl IsoProjection {
    /// Creates the projection of tiles `tile_size_px` wide and high, in which one unit of height
    /// raises a point by `height_px_per_unit` pixels.
    ///
    /// Classic isometric art uses tiles twice as wide as high, such as 128×64.
    ///
    /// # Panics
    ///
    /// Panics if one of the sizes is not a finite number greater than zero.
    #[must_use]
    pub fn new(tile_size_px: Vec2, height_px_per_unit: f32) -> Self {
        assert!(
            tile_size_px.is_finite() && tile_size_px.cmpgt(Vec2::ZERO).all(),
            "the tile size must be finite and greater than zero, got {tile_size_px}"
        );
        assert!(
            height_px_per_unit.is_finite() && height_px_per_unit > 0.0,
            "the height in pixels per unit must be finite and greater than zero, got \
             {height_px_per_unit}"
        );
        let half_tile_px = tile_size_px / 2.0;
        // The view direction is the one along which the screen position does not change: it is
        // orthogonal to the rows (half_w, -half_w, 0) and (half_h, half_h, -height) of the
        // projection. Their cross product, (half_w * height, half_w * height, 2 * half_w *
        // half_h), points towards the camera; it is divided by half_w, which keeps the direction
        // and avoids multiplying the sizes together.
        let towards_camera =
            Vec3::new(height_px_per_unit, height_px_per_unit, tile_size_px.y).normalize();
        Self {
            half_tile_px,
            height_px_per_unit,
            towards_camera,
        }
    }

    /// Projects a world position onto the screen.
    #[inline]
    #[must_use]
    pub fn to_screen(&self, position: WorldPos) -> ScreenPos {
        let Vec3 { x, y, z } = position.0;
        ScreenPos::new(
            (x - y) * self.half_tile_px.x,
            (x + y) * self.half_tile_px.y - z * self.height_px_per_unit,
        )
    }

    /// Finds the world position at height `z` that projects to `screen`.
    ///
    /// A pixel covers a whole line of world positions: the height picks one of them. For
    /// example, `z = 0` gives the point of the ground under the mouse, once the position of the
    /// cursor in the window has been brought back through the camera.
    #[inline]
    #[must_use]
    pub fn to_world(&self, screen: ScreenPos, z: f32) -> WorldPos {
        let x_minus_y = screen.0.x / self.half_tile_px.x;
        let x_plus_y = (screen.0.y + z * self.height_px_per_unit) / self.half_tile_px.y;
        WorldPos::new(
            f32::midpoint(x_plus_y, x_minus_y),
            f32::midpoint(x_plus_y, -x_minus_y),
            z,
        )
    }

    /// Distance of a world position towards the camera, in tiles: of two positions that project
    /// to the same pixel, the one with the greater depth is in front.
    ///
    /// The depth grows with `x + y`, lower on the screen, and with `z`. Its origin is the origin
    /// of the world, so it can be negative: the renderer maps it to the range of its depth
    /// buffer.
    #[inline]
    #[must_use]
    pub fn depth(&self, position: WorldPos) -> f32 {
        position.0.dot(self.towards_camera)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Largest error accepted after a round trip through the screen.
    const EPSILON: f32 = 1e-4;

    fn pixel_art() -> IsoProjection {
        IsoProjection::new(Vec2::new(32.0, 16.0), 16.0)
    }

    #[test]
    fn axes_project_to_expected_directions() {
        let projection = pixel_art();
        assert_eq!(
            projection.to_screen(WorldPos::ZERO),
            ScreenPos::new(0.0, 0.0)
        );
        assert_eq!(
            projection.to_screen(WorldPos::new(1.0, 0.0, 0.0)),
            ScreenPos::new(16.0, 8.0)
        );
        assert_eq!(
            projection.to_screen(WorldPos::new(0.0, 1.0, 0.0)),
            ScreenPos::new(-16.0, 8.0)
        );
        assert_eq!(
            projection.to_screen(WorldPos::new(0.0, 0.0, 1.0)),
            ScreenPos::new(0.0, -16.0)
        );
    }

    #[test]
    fn tile_projects_to_diamond_of_tile_size() {
        let projection = IsoProjection::new(Vec2::new(64.0, 32.0), 40.0);
        let left = projection.to_screen(WorldPos::new(0.0, 1.0, 0.0));
        let right = projection.to_screen(WorldPos::new(1.0, 0.0, 0.0));
        let top = projection.to_screen(WorldPos::ZERO);
        let bottom = projection.to_screen(WorldPos::new(1.0, 1.0, 0.0));
        assert_eq!(right.0 - left.0, Vec2::new(64.0, 0.0));
        assert_eq!(bottom.0 - top.0, Vec2::new(0.0, 32.0));
    }

    #[test]
    fn to_world_inverts_to_screen() {
        let projection = IsoProjection::new(Vec2::new(30.0, 17.0), 21.0);
        let positions = [
            WorldPos::ZERO,
            WorldPos::new(3.5, -2.25, 0.0),
            WorldPos::new(-7.0, 12.0, 4.5),
            WorldPos::new(100.0, 250.0, -3.0),
        ];
        for position in positions {
            let screen = projection.to_screen(position);
            let back = projection.to_world(screen, position.0.z);
            assert!(
                back.0.abs_diff_eq(position.0, EPSILON),
                "{position:?} came back as {back:?}"
            );
        }
    }

    #[test]
    fn to_world_on_ground_gives_tile_under_pixel() {
        let projection = pixel_art();
        assert_eq!(
            projection.to_world(ScreenPos::new(0.0, 16.0), 0.0),
            WorldPos::new(1.0, 1.0, 0.0)
        );
    }

    #[test]
    fn view_direction_keeps_screen_position() {
        let projection = IsoProjection::new(Vec2::new(32.0, 16.0), 20.0);
        let position = WorldPos::new(2.0, -1.0, 0.5);
        let along_view = position + projection.towards_camera * 3.0;
        assert!(
            projection
                .to_screen(along_view)
                .0
                .abs_diff_eq(projection.to_screen(position).0, EPSILON)
        );
        assert!(projection.depth(along_view) > projection.depth(position));
    }

    #[test]
    fn higher_and_lower_on_screen_are_in_front() {
        let projection = pixel_art();
        let ground = WorldPos::new(1.0, 1.0, 0.0);
        // Same pixel as `ground`, one tile closer along x and y and one tile higher.
        let raised = WorldPos::new(2.0, 2.0, 1.0);
        assert_eq!(projection.to_screen(raised), projection.to_screen(ground));
        assert!(projection.depth(raised) > projection.depth(ground));
        assert!(projection.depth(ground + Vec3::Z) > projection.depth(ground));
        assert!(projection.depth(ground + Vec3::X) > projection.depth(ground));
        assert!(projection.depth(ground + Vec3::Y) > projection.depth(ground));
        assert_eq!(
            projection.depth(ground + Vec3::X - Vec3::Y),
            projection.depth(ground)
        );
    }

    #[test]
    #[should_panic(expected = "tile size")]
    fn new_rejects_empty_tile() {
        let _ = IsoProjection::new(Vec2::new(32.0, 0.0), 16.0);
    }

    #[test]
    #[should_panic(expected = "height in pixels")]
    fn new_rejects_negative_height() {
        let _ = IsoProjection::new(Vec2::new(32.0, 16.0), -1.0);
    }
}
