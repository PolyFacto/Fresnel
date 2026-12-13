//! How much light makes a white pixel: the camera's exposure.

/// The camera's exposure: like a camera's aperture, shutter and ISO together, it sets how bright the world shows
/// (ADR 0043).
///
/// Lights are in physical units: a torch-lit hall is a thousand times darker than a sunny field. The exposure
/// brings either to the screen: set it for what the scene shows, through volumes
/// ([`PostProcess::exposure_ev100`](crate::PostProcess::exposure_ev100)); the frame's is
/// [`FramePostProcess::exposure`](crate::FramePostProcess::exposure).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exposure {
    /// Exposure value at ISO 100, as photographers count it: each step up halves the brightness shown. About
    /// 15 for a sunny day outside, 7 for a lit room, 2 for a street at night, −2 under a full moon.
    pub ev100: f32,
}

/// How much brighter than the exposure's luminance a sensor saturates: 78 / (100 × 0.65), the camera
/// industry's convention (ISO 12232), with a lens letting 65 % of the light through.
const SATURATION_FACTOR: f32 = 1.2;

impl Exposure {
    /// An exposure value of 0: a dim scene, 1.2 candelas per square meter exposed to 1.
    pub const DEFAULT: Self = Self { ev100: 0.0 };

    /// What multiplies a luminance, in candelas per square meter, to give the exposed value: 1 is the white a
    /// clip would show, which the [`Tonemapping`](crate::Tonemapping) rolls off; 0.18 is middle grey.
    #[must_use]
    pub fn scale(self) -> f32 {
        1.0 / (SATURATION_FACTOR * self.ev100.exp2())
    }
}

impl Default for Exposure {
    /// [`DEFAULT`](Self::DEFAULT).
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_up_halves_the_brightness() {
        let scale = |ev100| Exposure { ev100 }.scale();
        assert!((scale(0.0) - 1.0 / SATURATION_FACTOR).abs() < f32::EPSILON);
        assert!((scale(3.0) * 2.0 - scale(2.0)).abs() < f32::EPSILON);
        assert!((scale(-1.0) - 2.0 * scale(0.0)).abs() < f32::EPSILON);
    }
}
