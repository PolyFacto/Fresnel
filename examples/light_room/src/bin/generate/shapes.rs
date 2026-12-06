//! The primitives, as exact shapes of the world, and where a line of sight meets their surface.
//!
//! Every shape is convex: a line of sight meets it along one span, which enters it on the side
//! away from the camera and leaves it on the side facing it. The point the camera sees is where
//! the span leaves the shape. The spans are computed with arithmetic and square roots only, which
//! give the same bits on every platform.

use fresnel_engine::math::glam::DVec3;

/// A line of sight: the points `origin + t * direction`, for every `t`, which all project to the
/// same pixel. `direction` points towards the camera.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ray {
    pub(crate) origin: DVec3,
    pub(crate) direction: DVec3,
}

impl Ray {
    /// The point of the line at `t`.
    pub(crate) fn at(self, t: f64) -> DVec3 {
        self.origin + self.direction * t
    }
}

/// The point of a shape the camera sees along a line of sight.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hit {
    /// Where it lies on the line of sight (see [`Ray::at`]).
    pub(crate) t: f64,
    /// The direction its surface faces, in the world, of length 1.
    pub(crate) normal: DVec3,
}

/// The part of a line of sight inside a convex shape.
#[derive(Clone, Copy, Debug)]
struct Span {
    enter: f64,
    exit: f64,
    /// The direction the surface faces where the line leaves the shape.
    normal: DVec3,
}

impl Span {
    /// The part of the line inside both spans, if any.
    fn and(self, other: Self) -> Option<Self> {
        let enter = self.enter.max(other.enter);
        let (exit, normal) = if other.exit < self.exit {
            (other.exit, other.normal)
        } else {
            (self.exit, self.normal)
        };
        (enter <= exit).then_some(Self {
            enter,
            exit,
            normal,
        })
    }

    fn hit(self) -> Hit {
        Hit {
            t: self.exit,
            normal: self.normal,
        }
    }
}

/// A primitive, standing on the origin of the world: the centre of its base is the origin, its
/// vertical axis the `z` axis.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Shape {
    /// A box whose faces are square to the axes, around `centre`, of `half_size` along each
    /// axis.
    Box { centre: DVec3, half_size: DVec3 },
    /// A sphere of `radius` around `centre`.
    Sphere { centre: DVec3, radius: f64 },
    /// A vertical cylinder of `radius` around the `z` axis, from the height `bottom` to `top`.
    Cylinder { radius: f64, bottom: f64, top: f64 },
    /// A vertical capsule of `radius` around the `z` axis, from the height `bottom` to `top`:
    /// a cylinder closed by two half spheres.
    Capsule { radius: f64, bottom: f64, top: f64 },
}

impl Shape {
    /// The point of the shape the camera sees along `ray`, if the line meets it.
    pub(crate) fn hit(self, ray: Ray) -> Option<Hit> {
        match self {
            Self::Box { centre, half_size } => box_span(ray, centre, half_size).map(Span::hit),
            Self::Sphere { centre, radius } => sphere_span(ray, centre, radius).map(Span::hit),
            Self::Cylinder {
                radius,
                bottom,
                top,
            } => cylinder_span(ray, radius, bottom, top).map(Span::hit),
            Self::Capsule {
                radius,
                bottom,
                top,
            } => {
                // The capsule is convex, and the union of the cylinder and the two spheres: the
                // line leaves it where it leaves the last of them.
                let pieces = [
                    cylinder_span(ray, radius, bottom + radius, top - radius),
                    sphere_span(ray, DVec3::new(0.0, 0.0, bottom + radius), radius),
                    sphere_span(ray, DVec3::new(0.0, 0.0, top - radius), radius),
                ];
                pieces
                    .into_iter()
                    .flatten()
                    .reduce(|last, span| if span.exit > last.exit { span } else { last })
                    .map(Span::hit)
            }
        }
    }

    /// The smallest and the largest corners of a box that holds the shape.
    pub(crate) fn bounds(self) -> (DVec3, DVec3) {
        match self {
            Self::Box { centre, half_size } => (centre - half_size, centre + half_size),
            Self::Sphere { centre, radius } => (centre - radius, centre + radius),
            Self::Cylinder {
                radius,
                bottom,
                top,
            }
            | Self::Capsule {
                radius,
                bottom,
                top,
            } => (
                DVec3::new(-radius, -radius, bottom),
                DVec3::new(radius, radius, top),
            ),
        }
    }
}

/// The part of `ray` between the two planes square to `axis` at `min` and `max` along it.
fn slab_span(ray: Ray, axis: DVec3, min: f64, max: f64) -> Option<Span> {
    let origin = ray.origin.dot(axis);
    let direction = ray.direction.dot(axis);
    if direction == 0.0 {
        return (min..=max).contains(&origin).then_some(Span {
            enter: f64::NEG_INFINITY,
            exit: f64::INFINITY,
            normal: axis,
        });
    }
    let to_min = (min - origin) / direction;
    let to_max = (max - origin) / direction;
    // The line leaves through the plane it goes towards: the one at `max` when it goes along
    // `axis`.
    Some(if direction > 0.0 {
        Span {
            enter: to_min,
            exit: to_max,
            normal: axis,
        }
    } else {
        Span {
            enter: to_max,
            exit: to_min,
            normal: -axis,
        }
    })
}

fn box_span(ray: Ray, centre: DVec3, half_size: DVec3) -> Option<Span> {
    let along = |axis: DVec3| {
        let middle = centre.dot(axis);
        let half = half_size.dot(axis);
        slab_span(ray, axis, middle - half, middle + half)
    };
    along(DVec3::X)?
        .and(along(DVec3::Y)?)?
        .and(along(DVec3::Z)?)
}

fn sphere_span(ray: Ray, centre: DVec3, radius: f64) -> Option<Span> {
    // |origin + t * direction - centre|² = radius², a quadratic in `t`.
    let from_centre = ray.origin - centre;
    let a = ray.direction.length_squared();
    let half_b = ray.direction.dot(from_centre);
    let c = from_centre.length_squared() - radius * radius;
    let (enter, exit) = roots(a, half_b, c)?;
    Some(Span {
        enter,
        exit,
        normal: (ray.at(exit) - centre) / radius,
    })
}

fn cylinder_span(ray: Ray, radius: f64, bottom: f64, top: f64) -> Option<Span> {
    // The infinite cylinder around the `z` axis: the same quadratic as the sphere, on `x` and
    // `y` only.
    let flat = DVec3::new(1.0, 1.0, 0.0);
    let origin = ray.origin * flat;
    let direction = ray.direction * flat;
    let a = direction.length_squared();
    let side = if a == 0.0 {
        (origin.length_squared() <= radius * radius).then_some(Span {
            enter: f64::NEG_INFINITY,
            exit: f64::INFINITY,
            normal: DVec3::Z,
        })?
    } else {
        let (enter, exit) = roots(
            a,
            direction.dot(origin),
            origin.length_squared() - radius * radius,
        )?;
        Span {
            enter,
            exit,
            normal: ray.at(exit) * flat / radius,
        }
    };
    side.and(slab_span(ray, DVec3::Z, bottom, top)?)
}

/// The two roots of `a * t² + 2 * half_b * t + c`, the smaller first, if it has any. `a` is
/// greater than zero.
fn roots(a: f64, half_b: f64, c: f64) -> Option<(f64, f64)> {
    let discriminant = half_b * half_b - a * c;
    if discriminant < 0.0 {
        return None;
    }
    let root = discriminant.sqrt();
    Some(((-half_b - root) / a, (-half_b + root) / a))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of sight looking straight down, through `(x, y)`.
    fn down_at(x: f64, y: f64) -> Ray {
        Ray {
            origin: DVec3::new(x, y, 0.0),
            direction: DVec3::Z,
        }
    }

    fn assert_hit(hit: Option<Hit>, t: f64, normal: DVec3) {
        let hit = hit.expect("the line meets the shape");
        assert!((hit.t - t).abs() < 1e-12, "t is {}, not {t}", hit.t);
        assert!(
            (hit.normal - normal).length() < 1e-12,
            "the normal is {}, not {normal}",
            hit.normal
        );
    }

    #[test]
    fn the_camera_sees_the_top_of_a_box_from_above() {
        let shape = Shape::Box {
            centre: DVec3::new(0.0, 0.0, 0.5),
            half_size: DVec3::splat(0.5),
        };
        assert_hit(shape.hit(down_at(0.2, -0.3)), 1.0, DVec3::Z);
        assert!(shape.hit(down_at(0.6, 0.0)).is_none());
    }

    #[test]
    fn the_camera_sees_the_side_of_a_box_facing_it() {
        let shape = Shape::Box {
            centre: DVec3::ZERO,
            half_size: DVec3::splat(1.0),
        };
        let ray = Ray {
            origin: DVec3::new(0.0, 0.5, 0.5),
            direction: DVec3::X,
        };
        assert_hit(shape.hit(ray), 1.0, DVec3::X);
        let ray = Ray {
            direction: -DVec3::X,
            ..ray
        };
        assert_hit(shape.hit(ray), 1.0, -DVec3::X);
    }

    #[test]
    fn the_normal_of_a_sphere_points_away_from_its_centre() {
        let shape = Shape::Sphere {
            centre: DVec3::new(0.0, 0.0, 0.5),
            radius: 0.5,
        };
        assert_hit(shape.hit(down_at(0.0, 0.0)), 1.0, DVec3::Z);
        let x = 0.3;
        let z = 0.5 + (0.25_f64 - x * x).sqrt();
        assert_hit(
            shape.hit(down_at(x, 0.0)),
            z,
            DVec3::new(x, 0.0, z - 0.5) / 0.5,
        );
        assert!(shape.hit(down_at(0.0, 0.51)).is_none());
    }

    #[test]
    fn the_camera_sees_the_cap_or_the_side_of_a_cylinder() {
        let shape = Shape::Cylinder {
            radius: 0.5,
            bottom: 0.0,
            top: 1.0,
        };
        assert_hit(shape.hit(down_at(0.4, 0.0)), 1.0, DVec3::Z);
        let side = Ray {
            origin: DVec3::new(0.0, 0.0, 0.5),
            direction: DVec3::Y,
        };
        assert_hit(shape.hit(side), 0.5, DVec3::Y);
        let above = Ray {
            origin: DVec3::new(0.0, 0.0, 1.5),
            direction: DVec3::Y,
        };
        assert!(shape.hit(above).is_none());
    }

    #[test]
    fn a_capsule_is_rounded_at_both_ends() {
        let shape = Shape::Capsule {
            radius: 0.25,
            bottom: 0.0,
            top: 1.0,
        };
        assert_hit(shape.hit(down_at(0.0, 0.0)), 1.0, DVec3::Z);
        let x = 0.2;
        let z = 0.75 + (0.0625_f64 - x * x).sqrt();
        assert_hit(
            shape.hit(down_at(x, 0.0)),
            z,
            DVec3::new(x, 0.0, z - 0.75) / 0.25,
        );
        let side = Ray {
            origin: DVec3::new(0.0, 0.0, 0.5),
            direction: DVec3::X,
        };
        assert_hit(shape.hit(side), 0.25, DVec3::X);
        let below = Ray {
            origin: DVec3::new(0.0, 0.0, 0.25),
            direction: -DVec3::Z,
        };
        assert_hit(shape.hit(below), 0.25, -DVec3::Z);
    }

    #[test]
    fn the_bounds_hold_the_shape() {
        let shape = Shape::Capsule {
            radius: 0.25,
            bottom: 0.0,
            top: 1.0,
        };
        assert_eq!(
            shape.bounds(),
            (DVec3::new(-0.25, -0.25, 0.0), DVec3::new(0.25, 0.25, 1.0))
        );
    }
}
