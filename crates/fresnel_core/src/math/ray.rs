//! Half-lines through the world: what is under the cursor, what a shot hits.

use glam::Vec3;

/// Below this cosine between a ray and a plane's normal, the ray counts as parallel to the plane: it meets it
/// too far away, or nowhere, for the point to mean anything.
const PARALLEL_COSINE: f32 = 1e-6;

/// A half-line starting at an origin and going on forever in one direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    origin: Vec3,
    direction: Vec3,
}

impl Ray {
    /// The ray from `origin` towards `direction`, of any non-zero length: it is normalized.
    ///
    /// # Panics
    ///
    /// In debug builds, if `direction` is zero or not finite: such a ray has no direction.
    #[must_use]
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        let direction = direction.normalize_or_zero();
        debug_assert!(direction != Vec3::ZERO, "a ray needs a direction");
        Self { origin, direction }
    }

    /// Where the ray starts.
    #[must_use]
    pub fn origin(&self) -> Vec3 {
        self.origin
    }

    /// Where the ray goes, of unit length.
    #[must_use]
    pub fn direction(&self) -> Vec3 {
        self.direction
    }

    /// The point `distance` meters along the ray.
    #[must_use]
    pub fn point_at(&self, distance: f32) -> Vec3 {
        self.origin + self.direction * distance
    }

    /// Where the ray meets the plane through `point` facing `normal` (of any non-zero length), or `None` if it
    /// runs parallel to the plane or the plane is behind its origin.
    #[must_use]
    pub fn intersect_plane(&self, point: Vec3, normal: Vec3) -> Option<Vec3> {
        let normal = normal.normalize_or_zero();
        let cosine = normal.dot(self.direction);
        if cosine.abs() < PARALLEL_COSINE {
            return None;
        }
        let distance = normal.dot(point - self.origin) / cosine;
        (distance >= 0.0).then(|| self.point_at(distance))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Largest rounding error accepted on computed coordinates, in meters.
    const TOLERANCE: f32 = 1e-5;

    fn assert_near(actual: Option<Vec3>, expected: Vec3) {
        let actual = actual.expect("a point");
        assert!(
            actual.abs_diff_eq(expected, TOLERANCE),
            "{actual} is not {expected}"
        );
    }

    #[test]
    fn direction_is_normalized() {
        let ray = Ray::new(Vec3::ZERO, Vec3::new(0.0, 3.0, -4.0));
        assert_near(Some(ray.direction()), Vec3::new(0.0, 0.6, -0.8));
        assert_near(Some(ray.point_at(5.0)), Vec3::new(0.0, 3.0, -4.0));
    }

    #[test]
    fn ray_meets_the_ground_below_it() {
        let ray = Ray::new(Vec3::new(1.0, 2.0, 10.0), Vec3::new(1.0, 0.0, -1.0));
        assert_near(
            ray.intersect_plane(Vec3::ZERO, Vec3::Z),
            Vec3::new(11.0, 2.0, 0.0),
        );
    }

    #[test]
    fn side_of_the_plane_does_not_matter() {
        let ray = Ray::new(Vec3::new(0.0, 0.0, -3.0), Vec3::Z);
        assert_eq!(ray.intersect_plane(Vec3::ZERO, Vec3::Z), Some(Vec3::ZERO));
        assert_eq!(ray.intersect_plane(Vec3::ZERO, -Vec3::Z), Some(Vec3::ZERO));
    }

    #[test]
    fn parallel_ray_misses_the_plane() {
        let ray = Ray::new(Vec3::new(0.0, 0.0, 1.0), Vec3::X);
        assert_eq!(ray.intersect_plane(Vec3::ZERO, Vec3::Z), None);
    }

    #[test]
    fn plane_behind_the_origin_is_missed() {
        let ray = Ray::new(Vec3::new(0.0, 0.0, 1.0), Vec3::Z);
        assert_eq!(ray.intersect_plane(Vec3::ZERO, Vec3::Z), None);
    }
}
