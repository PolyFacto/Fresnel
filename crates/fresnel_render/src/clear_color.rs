//! The color each frame starts from.

use fresnel_ecs::Resource;

/// The color the window is cleared to at the start of each frame, a resource the presentation may change.
///
/// Components are linear (not sRGB-encoded), from 0 to 1: the surface encodes them for the display. Without
/// the resource in the world, frames are cleared to [`ClearColor::default`], black.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClearColor {
    /// Red, linear, from 0 to 1.
    pub red: f32,
    /// Green, linear, from 0 to 1.
    pub green: f32,
    /// Blue, linear, from 0 to 1.
    pub blue: f32,
}

impl Resource for ClearColor {}

impl ClearColor {
    /// The color as the GPU clears to it: opaque, since the window shows nothing behind it.
    pub(crate) fn to_wgpu(self) -> wgpu::Color {
        wgpu::Color {
            r: f64::from(self.red),
            g: f64::from(self.green),
            b: f64::from(self.blue),
            a: 1.0,
        }
    }
}
