//! Colors as the renderer takes them.

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::{Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// An opaque color, linear (not sRGB-encoded): the surface encodes it for the display.
///
/// Components go from 0 to 1 for what a screen shows, or for the color of a light (its brightness given apart).
/// The default is black. Scene files write it `(red: 1.0, green: 0.5, blue: 0.5)`.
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

    /// Red, green and blue.
    pub(crate) fn to_vec3(self) -> Vec3 {
        Vec3::new(self.red, self.green, self.blue)
    }

    /// The color as shaders read it: red, green, blue, and an opaque alpha.
    pub(crate) fn to_vec4(self) -> Vec4 {
        Vec4::new(self.red, self.green, self.blue, 1.0)
    }
}

/// What red, green and blue each weigh in the luminance of a linear color (Rec. 709), as the eye sees them.
const LUMINANCE_WEIGHTS: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

/// The luminance of `rgb`, linear red, green and blue: one figure to compare lights of different colors by.
pub(crate) fn luminance(rgb: Vec3) -> f32 {
    rgb.dot(LUMINANCE_WEIGHTS)
}
