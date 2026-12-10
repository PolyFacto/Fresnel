//! Lines through the world, drawn over the frame: grids, axes, gizmos, collision shapes.

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::Vec3;
use fresnel_ecs::Resource;

use crate::color::Color;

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
    position: Vec3,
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
}
