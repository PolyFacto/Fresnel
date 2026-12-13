//! The shapes of volumes, and how far a point lies outside each.

use fresnel_core::math::{Vec2, Vec3};

/// Half of a whole: a box's half size from its full size, a cylinder's half height from its height.
const HALF: f32 = 0.5;

/// The side of the cube a volume becomes when a script makes it a box, in meters.
const DEFAULT_SIDE_M: f32 = 1.0;
/// The radius of the sphere or cylinder a volume becomes when a script makes it one, in meters.
const DEFAULT_RADIUS_M: f32 = 1.0;
/// The height of the cylinder a volume becomes when a script makes it one, in meters.
const DEFAULT_HEIGHT_M: f32 = 2.0;

/// The shape of a [`Volume`](crate::Volume), placed at its entity's `Position`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VolumeShape {
    /// A box centered on the position, turned about the vertical: a room askew to the world's axes.
    Box {
        /// Its size along its own x, y and z, in meters.
        size_m: Vec3,
        /// Where its own y axis points, in radians, as a compass seen from above: 0 along +Y, π/2 along +X.
        heading: f32,
    },
    /// A vertical cylinder centered on the position.
    Cylinder {
        /// In meters.
        radius_m: f32,
        /// In meters, half below the position and half above.
        height_m: f32,
    },
    /// A sphere centered on the position.
    Sphere {
        /// In meters.
        radius_m: f32,
    },
    /// The whole world: a global volume, needing no position.
    Everywhere,
}

impl VolumeShape {
    /// Every shape's name, as scripts and the profiling overlay give it, in the order of the variants.
    pub const NAMES: [&'static str; 4] = ["Box", "Cylinder", "Sphere", "Everywhere"];

    /// The shape's name: `"Box"`, `"Cylinder"`, `"Sphere"` or `"Everywhere"`.
    #[must_use]
    pub fn name(&self) -> &'static str {
        Self::NAMES[match self {
            Self::Box { .. } => 0,
            Self::Cylinder { .. } => 1,
            Self::Sphere { .. } => 2,
            Self::Everywhere => 3,
        }]
    }

    /// The shape named `name` ([`NAMES`](Self::NAMES)), at its default size: a cube of 1 m, unturned; a cylinder
    /// of 1 m radius and 2 m high; a sphere of 1 m radius. `None` for another name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "Box" => Self::Box {
                size_m: Vec3::splat(DEFAULT_SIDE_M),
                heading: 0.0,
            },
            "Cylinder" => Self::Cylinder {
                radius_m: DEFAULT_RADIUS_M,
                height_m: DEFAULT_HEIGHT_M,
            },
            "Sphere" => Self::Sphere {
                radius_m: DEFAULT_RADIUS_M,
            },
            "Everywhere" => Self::Everywhere,
            _ => return None,
        })
    }

    /// How far a point lies outside the shape, in meters, given its `offset` from the shape's position: 0 inside
    /// or on its surface, and everywhere for [`Everywhere`](Self::Everywhere).
    #[must_use]
    pub fn distance(&self, offset: Vec3) -> f32 {
        match *self {
            Self::Box { size_m, heading } => {
                let [right, forward] = heading_axes(heading);
                let local = Vec3::new(offset.dot(right), offset.dot(forward), offset.z);
                (local.abs() - size_m * HALF).max(Vec3::ZERO).length()
            }
            Self::Cylinder { radius_m, height_m } => {
                let across = (offset.truncate().length() - radius_m).max(0.0);
                let along = (offset.z.abs() - height_m * HALF).max(0.0);
                Vec2::new(across, along).length()
            }
            Self::Sphere { radius_m } => (offset.length() - radius_m).max(0.0),
            Self::Everywhere => 0.0,
        }
    }

    /// The radius of the smallest sphere around the shape's position holding the whole shape, in meters: infinite
    /// for [`Everywhere`](Self::Everywhere). What tells whether a camera may show some of it.
    #[must_use]
    pub fn bounding_radius(&self) -> f32 {
        match *self {
            Self::Box { size_m, .. } => (size_m * HALF).length(),
            Self::Cylinder { radius_m, height_m } => Vec2::new(radius_m, height_m * HALF).length(),
            Self::Sphere { radius_m } => radius_m,
            Self::Everywhere => f32::INFINITY,
        }
    }
}

/// The directions of a box of `heading` (radians, as a compass seen from above) along its own x and y axes, in
/// the world: its right and its front.
#[must_use]
pub fn heading_axes(heading: f32) -> [Vec3; 2] {
    let (sin, cos) = heading.sin_cos();
    [Vec3::new(cos, -sin, 0.0), Vec3::new(sin, cos, 0.0)]
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    /// Largest rounding error accepted on distances, in meters.
    const TOLERANCE: f32 = 1e-5;

    fn assert_near(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < TOLERANCE,
            "{actual} is not {expected}"
        );
    }

    #[test]
    fn a_box_is_at_no_distance_inside_and_on_its_faces() {
        let shape = VolumeShape::Box {
            size_m: Vec3::new(4.0, 2.0, 1.0),
            heading: 0.0,
        };
        assert_eq!(shape.distance(Vec3::ZERO), 0.0);
        assert_eq!(shape.distance(Vec3::new(2.0, 1.0, 0.5)), 0.0, "a corner");
        assert_near(shape.distance(Vec3::new(3.0, 0.0, 0.0)), 1.0);
        assert_near(shape.distance(Vec3::new(0.0, 0.0, -1.5)), 1.0);
    }

    #[test]
    fn beyond_a_box_s_corner_the_distance_is_to_the_corner() {
        let shape = VolumeShape::Box {
            size_m: Vec3::new(4.0, 2.0, 1.0),
            heading: 0.0,
        };
        assert_near(shape.distance(Vec3::new(2.3, 1.4, 0.0)), 0.5);
    }

    #[test]
    fn a_turned_box_turns_like_a_compass() {
        // Long along its own y: turned a quarter, it lies along x.
        let shape = VolumeShape::Box {
            size_m: Vec3::new(1.0, 6.0, 1.0),
            heading: FRAC_PI_2,
        };
        assert_near(shape.distance(Vec3::new(2.5, 0.0, 0.0)), 0.0);
        assert_near(shape.distance(Vec3::new(0.0, 2.5, 0.0)), 2.0);
        let [right, forward] = heading_axes(FRAC_PI_2);
        assert!(forward.abs_diff_eq(Vec3::X, TOLERANCE), "{forward}");
        assert!(right.abs_diff_eq(Vec3::NEG_Y, TOLERANCE), "{right}");
    }

    #[test]
    fn a_cylinder_is_measured_across_and_along_its_axis() {
        let shape = VolumeShape::Cylinder {
            radius_m: 2.0,
            height_m: 2.0,
        };
        assert_eq!(shape.distance(Vec3::new(1.5, 1.0, 0.9)), 0.0);
        assert_near(shape.distance(Vec3::new(0.0, 3.0, 0.0)), 1.0);
        assert_near(shape.distance(Vec3::new(0.0, 0.0, 3.0)), 2.0);
        assert_near(shape.distance(Vec3::new(5.0, 0.0, 5.0)), 5.0);
    }

    #[test]
    fn a_sphere_is_measured_from_its_surface() {
        let shape = VolumeShape::Sphere { radius_m: 2.0 };
        assert_eq!(shape.distance(Vec3::new(1.0, 1.0, 1.0)), 0.0);
        assert_near(shape.distance(Vec3::new(0.0, 0.0, -3.5)), 1.5);
    }

    #[test]
    fn everywhere_is_at_no_distance() {
        assert_eq!(VolumeShape::Everywhere.distance(Vec3::splat(1e6)), 0.0);
    }

    #[test]
    fn every_point_of_a_shape_lies_within_its_bounding_radius() {
        // Each shape and its farthest point from its position: a corner, the rim's edge, a pole.
        let shapes = [
            (
                VolumeShape::Box {
                    size_m: Vec3::new(4.0, 2.0, 1.0),
                    heading: 0.0,
                },
                Vec3::new(2.0, 1.0, 0.5),
            ),
            (
                VolumeShape::Cylinder {
                    radius_m: 2.0,
                    height_m: 3.0,
                },
                Vec3::new(0.0, 2.0, 1.5),
            ),
            (
                VolumeShape::Sphere { radius_m: 1.5 },
                Vec3::new(0.0, 0.0, -1.5),
            ),
        ];
        for (shape, farthest) in shapes {
            let radius = shape.bounding_radius();
            assert_eq!(shape.distance(farthest), 0.0, "{shape:?}");
            assert_near(radius, farthest.length());
            // Beyond the radius, in every direction along the axes and their diagonals, lies outside.
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        let direction = Vec3::new(x as f32, y as f32, z as f32).normalize_or_zero();
                        if direction != Vec3::ZERO {
                            let beyond = direction * (radius + TOLERANCE);
                            assert!(shape.distance(beyond) > 0.0, "{shape:?} at {beyond}");
                        }
                    }
                }
            }
        }
        assert_eq!(VolumeShape::Everywhere.bounding_radius(), f32::INFINITY);
    }

    #[test]
    fn shapes_are_found_by_their_name() {
        for name in VolumeShape::NAMES {
            let shape = VolumeShape::named(name).expect("a shape's name");
            assert_eq!(shape.name(), name);
        }
        assert_eq!(VolumeShape::named("Spere"), None);
    }
}
