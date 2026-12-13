//! Lines through the world, drawn over the frame: grids, axes, gizmos, collision shapes.

use std::f32::consts::TAU;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::Vec3;
use fresnel_ecs::Resource;

use crate::color::Color;

/// Segments of a circle ([`DebugLines::push_circle`]): round at any size it is drawn at.
const CIRCLE_SEGMENTS: u32 = 32;

/// Segments drawn in the world over everything else each frame, a resource the presentation fills: grids,
/// axes, markers, collision shapes, editor gizmos.
///
/// The segments stay, and are drawn every frame, until [`clear`](Self::clear)ed: a system that draws moving
/// things clears them each frame first. They are seen through the [`Camera`](crate::Camera), not hidden by what
/// stands in front of them, one pixel wide whatever the zoom, and colored as given (no lighting).
#[derive(Clone, Debug, Default)]
pub struct DebugLines {
    /// Two per segment, ready for the GPU.
    vertices: Vec<LineVertex>,
}

impl Resource for DebugLines {}

impl DebugLines {
    /// No segment.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the segment from `start` to `end`, in meters, colored `color`.
    pub fn push(&mut self, start: Vec3, end: Vec3, color: Color) {
        self.vertices.extend([
            LineVertex {
                position: start,
                color,
            },
            LineVertex {
                position: end,
                color,
            },
        ]);
    }

    /// Adds a circle around `center` of `radius_m` meters, in the plane of `axes` (two perpendicular directions of
    /// unit length), colored `color`.
    pub fn push_circle(&mut self, center: Vec3, axes: [Vec3; 2], radius_m: f32, color: Color) {
        let around = |segment: u32| {
            let angle = TAU * segment as f32 / CIRCLE_SEGMENTS as f32;
            center + (axes[0] * angle.cos() + axes[1] * angle.sin()) * radius_m
        };
        for segment in 0..CIRCLE_SEGMENTS {
            self.push(around(segment), around(segment + 1), color);
        }
    }

    /// Adds the twelve edges of the box at `center` reaching `half_sides` from it, three perpendicular vectors of
    /// the world, colored `color`.
    pub(crate) fn push_box(&mut self, center: Vec3, half_sides: [Vec3; 3], color: Color) {
        // Corner `index`'s bits say on which side of each half side it lies.
        let corner = |index: u8| {
            half_sides
                .iter()
                .zip([1, 2, 4])
                .fold(center, |corner, (half_side, bit)| {
                    if index & bit == 0 {
                        corner - *half_side
                    } else {
                        corner + *half_side
                    }
                })
        };
        for index in 0..8 {
            for bit in [1, 2, 4] {
                if index & bit == 0 {
                    self.push(corner(index), corner(index | bit), color);
                }
            }
        }
    }

    /// Removes every segment, keeping the memory they used for the next ones.
    pub fn clear(&mut self) {
        self.vertices.clear();
    }

    /// Adds the segments of `other`.
    pub(crate) fn extend_from(&mut self, other: &Self) {
        self.vertices.extend_from_slice(&other.vertices);
    }

    /// The segments' ends, two per segment, as the GPU reads them.
    pub(crate) fn vertices(&self) -> &[LineVertex] {
        &self.vertices
    }
}

/// An end of a segment, as the line shader reads it (`shaders/debug_lines.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct LineVertex {
    /// In the world, meters.
    pub(crate) position: Vec3,
    color: Color,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_are_two_vertices_each_until_cleared() {
        let mut lines = DebugLines::new();
        lines.push(Vec3::ZERO, Vec3::X, Color::new(1.0, 0.0, 0.0));
        lines.push(Vec3::ZERO, Vec3::Y, Color::new(0.0, 1.0, 0.0));
        assert_eq!(lines.vertices().len(), 4);
        lines.clear();
        assert!(lines.vertices().is_empty());
    }

    #[test]
    fn a_circle_s_segments_lie_on_it_and_close_it() {
        let mut lines = DebugLines::new();
        let center = Vec3::new(1.0, 2.0, 3.0);
        lines.push_circle(center, [Vec3::X, Vec3::Z], 2.0, Color::WHITE);
        let vertices = lines.vertices();
        assert_eq!(vertices.len(), 2 * CIRCLE_SEGMENTS as usize);
        for vertex in vertices {
            assert!(((vertex.position - center).length() - 2.0).abs() < 1e-5);
            assert!((vertex.position.y - center.y).abs() < 1e-6, "in the plane");
        }
        let first = vertices[0].position;
        let last = vertices[vertices.len() - 1].position;
        assert!(first.abs_diff_eq(last, 1e-5), "closed");
    }
}
