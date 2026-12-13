//! Colors as the renderer takes them.

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::{Vec3, Vec4};
use fresnel_volumes::Mix;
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

/// The colors [`Color::of_name`] picks from: told apart at a glance, linear.
const NAMED_COLORS: [Color; 8] = [
    Color::new(1.0, 0.55, 0.1),
    Color::new(0.15, 0.45, 1.0),
    Color::new(0.7, 0.75, 0.85),
    Color::new(0.9, 0.2, 0.85),
    Color::new(0.2, 1.0, 0.3),
    Color::new(1.0, 0.9, 0.1),
    Color::new(1.0, 0.15, 0.15),
    Color::new(0.1, 0.8, 0.75),
];
/// The start and the multiplier of the FNV-1a hash, on 32 bits: a name's color is the same on every machine and
/// in every version, unlike the standard library's hashers.
const FNV_OFFSET: u32 = 0x811c_9dc5;
const FNV_PRIME: u32 = 0x0100_0193;

impl Color {
    /// White: as a tint, leaves colors as they are.
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0);

    /// The color debug views draw what is named `name` in (a surface's collision): the same for the same name,
    /// always. One of a few colors told apart at a glance, so two names may share one: a view coloring by name
    /// shows which name each color stands for.
    #[must_use]
    pub fn of_name(name: &str) -> Self {
        let hash = name.bytes().fold(FNV_OFFSET, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(FNV_PRIME)
        });
        // Lossless: a remainder of the palette's length.
        NAMED_COLORS[(hash % NAMED_COLORS.len() as u32) as usize]
    }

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

/// Volumes blend colors channel by channel, linear.
impl Mix for Color {
    fn mix(self, towards: Self, weight: f32) -> Self {
        Self::new(
            self.red.mix(towards.red, weight),
            self.green.mix(towards.green, weight),
            self.blue.mix(towards.blue, weight),
        )
    }
}

/// What red, green and blue each weigh in the luminance of a linear color (Rec. 709), as the eye sees them.
const LUMINANCE_WEIGHTS: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

/// The luminance of `rgb`, linear red, green and blue: one figure to compare lights of different colors by.
pub(crate) fn luminance(rgb: Vec3) -> f32 {
    rgb.dot(LUMINANCE_WEIGHTS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_always_gets_the_same_color_and_the_test_kit_s_surfaces_differ() {
        assert_eq!(Color::of_name("felt"), Color::of_name("felt"));
        let kit = ["felt", "wood", "stone"].map(Color::of_name);
        assert_ne!(kit[0], kit[1]);
        assert_ne!(kit[0], kit[2]);
        assert_ne!(kit[1], kit[2]);
        assert!(NAMED_COLORS.contains(&Color::of_name("")));
    }
}
