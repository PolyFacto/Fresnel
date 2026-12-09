//! Colors as the renderer takes them.

use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};

/// An opaque color, linear (not sRGB-encoded): the surface encodes it for the display.
///
/// Components go from 0 to 1 for what a screen shows; lighting will later accept more (HDR). The default is
/// black. Scene files write it `(red: 1.0, green: 0.5, blue: 0.5)`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Color {
    /// Red, linear.
    pub red: f32,
    /// Green, linear.
    pub green: f32,
    /// Blue, linear.
    pub blue: f32,
}

impl Color {
    /// White: as a tint, leaves colors as they are.
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0);

    /// The color of linear components `red`, `green` and `blue`.
    #[must_use]
    pub const fn new(red: f32, green: f32, blue: f32) -> Self {
        Self { red, green, blue }
    }

    /// The color as wgpu takes it: opaque.
    pub(crate) fn to_wgpu(self) -> wgpu::Color {
        wgpu::Color {
            r: f64::from(self.red),
            g: f64::from(self.green),
            b: f64::from(self.blue),
            a: 1.0,
        }
    }
}
