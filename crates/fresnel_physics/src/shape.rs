//! The shapes of the colliders on the ground plane, and the geometry that tests them against
//! each other.
//!
//! Inside the crate, every shape is a rounded rectangle: a rectangle aligned with the axes, grown
//! by a radius on every side. A circle is a rounded rectangle of no size, a rectangle one of no
//! radius. The Minkowski sum of two rounded rectangles is a rounded rectangle too, whose size and
//! radius are the sums of theirs: one shape touches another when its centre enters their sum, so
//! every pair of shapes is tested with the same two functions, a distance and a ray cast.
//!
//! Along the height, a body or a sensor covers a [`Span`], from the height of its position up.

use fresnel_math::Vec2;
use serde::{Deserialize, Serialize};

/// The shape of an entity on the ground plane, centred on its position.
///
/// Sizes are in tiles. A negative or NaN size counts as `0.0`.
///
/// ```
/// use fresnel_math::Vec2;
/// use fresnel_physics::Shape;
///
/// let character = Shape::circle(0.3);
/// let wall = Shape::rect(Vec2::new(4.0, 0.5));
/// assert_eq!(wall, Shape::Rect { half_size: Vec2::new(2.0, 0.25) });
/// # let _ = character;
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    /// A circle: a character, a barrel, a tree.
    Circle {
        /// The radius of the circle, in tiles.
        radius: f32,
    },
    /// A rectangle aligned with the `x` and `y` axes: a wall, a crate, a tile.
    Rect {
        /// Half the size of the rectangle along `x` and `y`, in tiles.
        half_size: Vec2,
    },
}

impl Shape {
    /// A circle of radius `radius`, in tiles.
    #[must_use]
    pub fn circle(radius: f32) -> Self {
        Self::Circle { radius }
    }

    /// A rectangle of size `size` along `x` and `y`, in tiles: `Vec2::ONE` covers one tile.
    #[must_use]
    pub fn rect(size: Vec2) -> Self {
        Self::Rect {
            half_size: size / 2.0,
        }
    }

    /// The shape as a rounded rectangle.
    pub(crate) fn rounded(self) -> Rounded {
        // `max` gives `0.0` for NaN, so that a wrong size never spreads NaN through the physics.
        match self {
            Self::Circle { radius } => Rounded {
                half: Vec2::ZERO,
                radius: radius.max(0.0),
            },
            Self::Rect { half_size } => Rounded {
                half: Vec2::new(half_size.x.max(0.0), half_size.y.max(0.0)),
                radius: 0.0,
            },
        }
    }
}

/// A rectangle aligned with the axes and centred on the origin, grown by `radius` on every side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rounded {
    /// Half the size of the rectangle before it grows, along `x` and `y`.
    pub(crate) half: Vec2,
    /// How much the rectangle grows on every side.
    pub(crate) radius: f32,
}

/// Where a ray cast meets a shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hit {
    /// The fraction of the motion done at the contact, from `0.0` to `1.0`.
    pub(crate) time: f32,
    /// The normal of the surface at the contact, pointing out of the shape.
    pub(crate) normal: Vec2,
}

impl Rounded {
    /// The sum of the two shapes: a shape centred on the origin touches `self` when the centre of
    /// `other` enters it.
    pub(crate) fn sum(self, other: Self) -> Self {
        Self {
            half: self.half + other.half,
            radius: self.radius + other.radius,
        }
    }

    /// Half the size of the box that bounds the shape, along `x` and `y`.
    pub(crate) fn reach(self) -> Vec2 {
        self.half + Vec2::splat(self.radius)
    }

    /// The signed distance from `point` to the surface, negative inside, and the normal of the
    /// surface nearest to it, pointing out.
    pub(crate) fn distance(self, point: Vec2) -> (f32, Vec2) {
        let side = Vec2::new(sign(point.x), sign(point.y));
        let excess = point.abs() - self.half;
        if excess.x > 0.0 || excess.y > 0.0 {
            // Outside of the rectangle before it grows: the nearest point of the rectangle is on
            // an edge or a corner.
            let out = excess.max(Vec2::ZERO);
            let length = out.length();
            (length - self.radius, out * side / length)
        } else if excess.x > excess.y {
            (excess.x - self.radius, Vec2::new(side.x, 0.0))
        } else {
            (excess.y - self.radius, Vec2::new(0.0, side.y))
        }
    }

    /// Where a point that goes from `origin` by `motion` first meets the shape, if it does before
    /// the end of the motion and while moving into it.
    ///
    /// A point already on the surface or inside meets it at once when it moves into it, and never
    /// when it moves away.
    pub(crate) fn cast(self, origin: Vec2, motion: Vec2) -> Option<Hit> {
        let (distance, normal) = self.distance(origin);
        if distance <= 0.0 {
            return (motion.dot(normal) < 0.0).then_some(Hit { time: 0.0, normal });
        }
        // The shape is the union of two rectangles, one grown along `x` and one along `y`, and of
        // a circle on each corner of the rectangle before it grows.
        let mut first = cast_rect(origin, motion, self.half + Vec2::new(self.radius, 0.0));
        if self.radius > 0.0 {
            let grown_y = cast_rect(origin, motion, self.half + Vec2::new(0.0, self.radius));
            first = earliest(first, grown_y);
            for corner in [
                self.half,
                Vec2::new(-self.half.x, self.half.y),
                -self.half,
                Vec2::new(self.half.x, -self.half.y),
            ] {
                first = earliest(first, cast_circle(origin - corner, motion, self.radius));
            }
        }
        first.filter(|hit| motion.dot(hit.normal) < 0.0)
    }
}

/// How much two spans must share, in tiles, to overlap. Tops and bottoms computed from different
/// sums differ by rounding errors: without it, a floor whose top is a rounding error higher than
/// the next would stop a body as a wall, and a body stopped under a ceiling could end a rounding
/// error inside it.
pub(crate) const HEIGHT_SKIN: f32 = 1.0e-3;

/// The heights a body or a sensor covers, from `bottom` to `top`, in tiles: from minus to plus
/// infinity for one that covers every height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Span {
    pub(crate) bottom: f32,
    pub(crate) top: f32,
}

impl Span {
    /// The heights covered by something that rises `height` tiles from the height `z`.
    pub(crate) fn new(z: f32, height: f32) -> Self {
        if height == f32::INFINITY {
            return Self {
                bottom: f32::NEG_INFINITY,
                top: f32::INFINITY,
            };
        }
        // `max` gives `0.0` for NaN, so that a wrong height never spreads NaN through the physics.
        Self {
            bottom: z,
            top: z + height.max(0.0),
        }
    }

    /// Whether the two spans share more than [`HEIGHT_SKIN`] of heights. Two spans that only
    /// touch, such as a body standing on another, do not.
    pub(crate) fn overlaps(self, other: Self) -> bool {
        self.bottom < other.top - HEIGHT_SKIN && other.bottom < self.top - HEIGHT_SKIN
    }
}

/// The sign of `value`, `1.0` for zero.
fn sign(value: f32) -> f32 {
    if value < 0.0 { -1.0 } else { 1.0 }
}

/// The earlier of two hits, the first one on a tie.
fn earliest(first: Option<Hit>, second: Option<Hit>) -> Option<Hit> {
    match (first, second) {
        (Some(a), Some(b)) => Some(if b.time < a.time { b } else { a }),
        (a, b) => a.or(b),
    }
}

/// Where a point going from `origin` by `motion` enters the rectangle of half size `half`
/// centred on the origin, during the motion.
fn cast_rect(origin: Vec2, motion: Vec2, half: Vec2) -> Option<Hit> {
    let mut enter = f32::NEG_INFINITY;
    let mut exit = f32::INFINITY;
    let mut normal = Vec2::ZERO;
    for axis in 0..2 {
        let (start, step, size) = (origin[axis], motion[axis], half[axis]);
        if step == 0.0 {
            // Parallel to the sides of this axis: inside the band between them or never in.
            if start.abs() >= size {
                return None;
            }
            continue;
        }
        let near = (-size.copysign(step) - start) / step;
        let far = (size.copysign(step) - start) / step;
        if near > enter {
            enter = near;
            normal = Vec2::ZERO;
            normal[axis] = -sign(step);
        }
        exit = exit.min(far);
    }
    // Entering and leaving at once is crossing a rectangle of no thickness, which stops the point
    // as a thick one does.
    let time = enter.max(0.0);
    (time <= exit && time <= 1.0).then_some(Hit { time, normal })
}

/// Where a point going from `origin` by `motion` enters the circle of radius `radius` centred on
/// the origin, during the motion.
fn cast_circle(origin: Vec2, motion: Vec2, radius: f32) -> Option<Hit> {
    let a = motion.length_squared();
    let b = origin.dot(motion);
    let c = origin.length_squared() - radius * radius;
    // Moving away, or along the circle.
    if b >= 0.0 {
        return None;
    }
    let discriminant = b * b - a * c;
    if discriminant < 0.0 {
        return None;
    }
    let time = ((-b - discriminant.sqrt()) / a).max(0.0);
    // A point that starts inside, which rounding may give, gets the normal of where it is.
    (time <= 1.0).then(|| Hit {
        time,
        normal: (origin + motion * time).normalize_or_zero(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOLERANCE: f32 = 1.0e-5;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < TOLERANCE
    }

    fn close_vec(a: Vec2, b: Vec2) -> bool {
        close(a.x, b.x) && close(a.y, b.y)
    }

    fn rect(half: Vec2) -> Rounded {
        Shape::Rect { half_size: half }.rounded()
    }

    fn circle(radius: f32) -> Rounded {
        Shape::circle(radius).rounded()
    }

    #[test]
    fn negative_and_nan_sizes_count_as_zero() {
        assert_eq!(circle(-1.0), circle(0.0));
        assert_eq!(circle(f32::NAN), circle(0.0));
        assert_eq!(rect(Vec2::new(-1.0, f32::NAN)), rect(Vec2::ZERO));
    }

    #[test]
    fn the_sum_adds_the_sizes_and_the_radii() {
        let sum = circle(0.5).sum(rect(Vec2::new(1.0, 2.0)));
        assert_eq!(sum.half, Vec2::new(1.0, 2.0));
        assert!(close(sum.radius, 0.5));
        assert_eq!(sum.reach(), Vec2::new(1.5, 2.5));
    }

    #[test]
    fn the_distance_to_a_circle() {
        let (distance, normal) = circle(1.0).distance(Vec2::new(0.0, 3.0));
        assert!(close(distance, 2.0));
        assert!(close_vec(normal, Vec2::Y));
        let (distance, _) = circle(1.0).distance(Vec2::new(0.5, 0.0));
        assert!(close(distance, -0.5));
    }

    #[test]
    fn the_distance_to_a_rect_from_a_side_a_corner_and_inside() {
        let shape = rect(Vec2::new(2.0, 1.0));
        let (distance, normal) = shape.distance(Vec2::new(-5.0, 0.5));
        assert!(close(distance, 3.0));
        assert!(close_vec(normal, -Vec2::X));
        let (distance, normal) = shape.distance(Vec2::new(5.0, 5.0));
        assert!(close(distance, 5.0));
        assert!(close_vec(normal, Vec2::new(0.6, 0.8)));
        let (distance, normal) = shape.distance(Vec2::new(1.5, -0.25));
        assert!(close(distance, -0.5));
        assert!(close_vec(normal, Vec2::X));
    }

    #[test]
    fn the_distance_to_a_rounded_corner() {
        let shape = rect(Vec2::ONE).sum(circle(1.0));
        let (distance, normal) = shape.distance(Vec2::new(2.0, 2.0));
        assert!(close(distance, 2.0_f32.sqrt() - 1.0));
        assert!(close_vec(normal, Vec2::ONE.normalize()));
    }

    #[test]
    fn a_cast_meets_the_side_of_a_rect() {
        let hit = rect(Vec2::ONE)
            .cast(Vec2::new(-3.0, 0.5), Vec2::new(4.0, 0.0))
            .unwrap();
        assert!(close(hit.time, 0.5));
        assert_eq!(hit.normal, -Vec2::X);
    }

    #[test]
    fn a_cast_meets_a_rounded_corner() {
        let shape = rect(Vec2::ONE).sum(circle(1.0));
        // Along y = 1.5, the rounded corner at (1, 1) is met where x = 1 + sqrt(1 - 0.25).
        let hit = shape
            .cast(Vec2::new(5.0, 1.5), Vec2::new(-4.0, 0.0))
            .unwrap();
        let contact_x = 1.0 + 0.75_f32.sqrt();
        assert!(close(hit.time, (5.0 - contact_x) / 4.0));
        assert!(close_vec(hit.normal, Vec2::new(contact_x - 1.0, 0.5)));
    }

    #[test]
    fn a_cast_meets_a_circle() {
        let hit = circle(1.0)
            .cast(Vec2::new(0.0, -3.0), Vec2::new(0.0, 4.0))
            .unwrap();
        assert!(close(hit.time, 0.5));
        assert!(close_vec(hit.normal, -Vec2::Y));
    }

    #[test]
    fn a_cast_that_stops_short_or_passes_by_misses() {
        let shape = rect(Vec2::ONE).sum(circle(0.5));
        assert_eq!(shape.cast(Vec2::new(-5.0, 0.0), Vec2::new(2.0, 0.0)), None);
        assert_eq!(shape.cast(Vec2::new(-5.0, 3.0), Vec2::new(10.0, 0.0)), None);
        assert_eq!(shape.cast(Vec2::new(5.0, 0.0), Vec2::new(2.0, 0.0)), None);
    }

    #[test]
    fn a_cast_meets_a_rect_of_no_thickness() {
        let wall = rect(Vec2::new(2.0, 0.0));
        let hit = wall
            .cast(Vec2::new(0.5, -1.0), Vec2::new(0.0, 2.0))
            .unwrap();
        assert!(close(hit.time, 0.5));
        assert_eq!(hit.normal, -Vec2::Y);
        let hit = wall
            .sum(rect(Vec2::new(0.5, 0.0)))
            .cast(Vec2::new(2.2, 1.0), Vec2::new(0.0, -2.0))
            .unwrap();
        assert!(close(hit.time, 0.5));
        assert_eq!(hit.normal, Vec2::Y);
    }

    #[test]
    fn a_cast_along_a_side_misses() {
        let shape = rect(Vec2::ONE);
        assert_eq!(shape.cast(Vec2::new(-5.0, 1.0), Vec2::new(10.0, 0.0)), None);
    }

    #[test]
    fn a_cast_from_the_surface_meets_it_only_when_moving_in() {
        let shape = rect(Vec2::ONE);
        let hit = shape
            .cast(Vec2::new(-1.0, 0.0), Vec2::new(1.0, 1.0))
            .unwrap();
        assert_eq!(hit.time, 0.0);
        assert_eq!(hit.normal, -Vec2::X);
        assert_eq!(shape.cast(Vec2::new(-1.0, 0.0), Vec2::new(-1.0, 1.0)), None);
        assert_eq!(shape.cast(Vec2::new(-1.0, 0.0), Vec2::new(0.0, 1.0)), None);
    }
}
