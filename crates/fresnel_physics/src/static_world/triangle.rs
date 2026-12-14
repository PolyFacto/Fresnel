//! A triangle of the static world, and how a sphere or a ray meets it: both sides collide, and a contact on an
//! inactive edge or corner takes the triangle's normal (ADR 0056).

use fresnel_core::math::Vec3;

use super::geometry::{self, Feature};
use super::{Contact, RayHit, SurfaceId, SweepHit};

/// First bit of [`WorldTriangle::active`] for its corners: corner `i` is bit `CORNER_SHIFT + i`.
const CORNER_SHIFT: u8 = 3;
/// Most of its motion a sphere touching a triangle moves into it while sliding along it, as a share of the
/// motion's length: fifty times what rounding leaves of a motion along the triangle, two parts in ten million at
/// most over the tests' shots. Moving into it by more, it hits it.
const SLIDE_APPROACH: f32 = 1e-5;

/// A triangle of the static world, in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WorldTriangle {
    pub(super) corners: [Vec3; 3],
    /// Its unit normal, by the winding of its corners. Both sides collide.
    pub(super) normal: Vec3,
    /// Which of its edges and corners are active: a contact there takes the direction from the contact to the
    /// sphere, where an inactive one takes the triangle's normal. Bits from [`active_bits`]: edge `i`, from
    /// corner `i` to corner `i + 1`, is bit `i`; corner `i` is bit `3 + i`.
    pub(super) active: u8,
    pub(super) surface: SurfaceId,
}

/// The bits of [`WorldTriangle::active`]: which of a triangle's three edges, then three corners, are active.
pub(super) fn active_bits(edges: [bool; 3], corners: [bool; 3]) -> u8 {
    let bits = |flags: [bool; 3]| {
        flags
            .iter()
            .enumerate()
            .fold(0u8, |bits, (index, &is_active)| {
                bits | (u8::from(is_active) << index)
            })
    };
    bits(edges) | (bits(corners) << CORNER_SHIFT)
}

/// Where a sphere touches a triangle: the point of the triangle, and the feature it lies on.
type Touch = (Vec3, Feature);

impl WorldTriangle {
    /// The lowest and highest corner of the box around the triangle.
    pub(super) fn bounds(&self) -> (Vec3, Vec3) {
        let [a, b, c] = self.corners;
        (a.min(b).min(c), a.max(b).max(c))
    }

    /// Whether a contact on `feature` takes the direction from the contact to the sphere.
    fn is_active(&self, feature: Feature) -> bool {
        match feature {
            Feature::Face => false,
            Feature::Edge(edge) => self.active & (1 << edge) != 0,
            Feature::Corner(corner) => {
                self.active & (1 << (usize::from(CORNER_SHIFT) + corner)) != 0
            }
        }
    }

    /// The normal of a contact between a sphere centered on `center` and the triangle at `touch`: from the
    /// triangle towards the sphere. `motion` turns the triangle's normal when the center lies in its plane:
    /// against the motion.
    fn contact_normal(&self, center: Vec3, (point, feature): Touch, motion: Vec3) -> Vec3 {
        let separation = center - point;
        if self.is_active(feature) {
            let distance_squared = separation.dot(separation);
            if distance_squared > 0.0 {
                return separation / distance_squared.sqrt();
            }
        }
        let side = separation.dot(self.normal);
        if side > 0.0 || (side == 0.0 && motion.dot(self.normal) < 0.0) {
            self.normal
        } else {
            -self.normal
        }
    }

    /// The contact of a sphere of radius `radius_m` centered on `center` with the triangle, if it touches it.
    pub(super) fn contact(&self, center: Vec3, radius_m: f32) -> Option<Contact> {
        let touch = geometry::closest_point(center, self.corners);
        let separation = center - touch.0;
        if separation.dot(separation) > radius_m * radius_m {
            return None;
        }
        let normal = self.contact_normal(center, touch, Vec3::ZERO);
        let depth_m = radius_m - separation.dot(normal);
        (depth_m >= 0.0).then_some(Contact {
            point: touch.0,
            normal,
            depth_m,
            surface: self.surface,
        })
    }

    /// The first contact of a sphere of radius `radius_m` centered on `center + motion × t` with the triangle,
    /// for `t` from 0 to 1: only a contact the sphere moves into, against its normal. A sphere already touching
    /// the triangle and moving into it meets it at 0, unless it slides along it ([`SLIDE_APPROACH`]).
    pub(super) fn sweep(&self, center: Vec3, radius_m: f32, motion: Vec3) -> Option<SweepHit> {
        let start = geometry::closest_point(center, self.corners);
        let separation = center - start.0;
        if separation.dot(separation) <= radius_m * radius_m {
            return self.moving_into(0.0, center, start, motion);
        }
        if let Some((time, point)) =
            geometry::sweep_face(center, radius_m, motion, self.corners, self.normal)
        {
            // Inside the triangle: nothing on its border comes first.
            return self.moving_into(time, center + motion * time, (point, Feature::Face), motion);
        }
        let edges = (0..3).filter_map(|edge| {
            let from = self.corners[edge];
            let to = self.corners[(edge + 1) % 3];
            geometry::sweep_segment(center, radius_m, motion, from, to)
                .map(|(time, point)| (time, (point, Feature::Edge(edge))))
        });
        let corners = self
            .corners
            .iter()
            .enumerate()
            .filter_map(|(corner, &point)| {
                geometry::sweep_point(center, radius_m, motion, point)
                    .map(|time| (time, (point, Feature::Corner(corner))))
            });
        edges
            .chain(corners)
            .filter_map(|(time, touch)| {
                self.moving_into(time, center + motion * time, touch, motion)
            })
            .reduce(SweepHit::first)
    }

    /// The hit at `touch` of a sphere centered on `center` at `time`, if `motion` moves it into the contact.
    ///
    /// A sphere touching the triangle from the start, at a `time` of 0, hits it only if it moves into it by more
    /// than [`SLIDE_APPROACH`] of its motion; under it, it slides along the triangle. A motion along a triangle
    /// rounds into it as often as away from it: a hit there would stop, try after try, a sphere that has nothing
    /// to respond to.
    fn moving_into(&self, time: f32, center: Vec3, touch: Touch, motion: Vec3) -> Option<SweepHit> {
        let normal = self.contact_normal(center, touch, motion);
        let approach = -motion.dot(normal);
        let slide = if time > 0.0 {
            0.0
        } else {
            SLIDE_APPROACH * SLIDE_APPROACH * motion.dot(motion)
        };
        (approach > 0.0 && approach * approach > slide).then_some(SweepHit {
            time,
            point: touch.0,
            normal,
            surface: self.surface,
        })
    }

    /// Where the line `origin + direction × t` crosses the triangle, from either side, for a `t` of 0 or more:
    /// `t` as the hit's distance, its normal turned towards the origin.
    pub(super) fn cast(&self, origin: Vec3, direction: Vec3) -> Option<RayHit> {
        let distance_m = geometry::cross_triangle(origin, direction, self.corners)?;
        let normal = if direction.dot(self.normal) < 0.0 {
            self.normal
        } else {
            -self.normal
        };
        Some(RayHit {
            distance_m,
            point: origin + direction * distance_m,
            normal,
            surface: self.surface,
        })
    }
}
