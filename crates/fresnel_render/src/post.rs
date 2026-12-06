//! The post-processing effects of a frame and their settings: the exposure, the bloom, the colour
//! grading and the vignette, which run on the HDR image after the lighting.
//!
//! They run in this order: the exposure scales the HDR image, the bloom adds the light that
//! spreads around its brightest pixels, the colour grading changes its colours, still in HDR, the
//! tonemapping brings it to the range of the screen, and the vignette darkens its edges. An effect
//! whose settings change nothing is turned off, and costs nothing.

use bytemuck::{Pod, Zeroable};
use fresnel_ecs::Resource;
use fresnel_math::Vec3;
use fresnel_math::glam::Mat3;

use crate::pass::srgb_to_linear;

/// White, in sRGB.
const WHITE: [u8; 3] = [u8::MAX; 3];
/// Black, in sRGB.
const BLACK: [u8; 3] = [0; 3];

/// The threshold of the default bloom, in linear values: the pixels brighter than white bloom.
const DEFAULT_THRESHOLD: f32 = 1.0;
/// The soft knee of the default bloom: the pixels start to bloom from half the threshold.
const DEFAULT_SOFT_KNEE: f32 = 0.5;
/// How far the light of the default bloom spreads, as in Unity.
const DEFAULT_SCATTER: f32 = 0.7;
/// The smoothness of the default vignette, as in Unity.
const DEFAULT_SMOOTHNESS: f32 = 0.2;

/// The settings of the post-processing effects of a frame.
///
/// The renderer reads it from the world each frame: a world without one, or one whose effects
/// are all left at their defaults, is drawn without post-processing. The effects run on the HDR
/// image, in this order: the [`Exposure`], the [`Bloom`], the [`ColorGrading`], then the
/// tonemapping, then the [`Vignette`]. Each one is turned off by its default settings, and then
/// costs nothing.
///
/// It is part of the presentation, and is not saved: the game sets it, for now, as it wants the
/// frame to look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PostProcess {
    /// How bright the image is, before the other effects.
    pub exposure: Exposure,
    /// The light that spreads around the brightest pixels.
    pub bloom: Bloom,
    /// The changes to the colours of the image, before the tonemapping.
    pub color_grading: ColorGrading,
    /// The darkening of the edges of the screen, after the tonemapping.
    pub vignette: Vignette,
}

impl Resource for PostProcess {}

/// The exposure of the image: how bright it is shown, before the other effects.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Exposure {
    /// The change of brightness, in stops: each stop doubles it. `0.0` by default, which turns
    /// the exposure off; `-1.0` shows the image half as bright.
    pub ev: f32,
}

impl Exposure {
    /// Whether it changes the image.
    pub(crate) fn is_on(self) -> bool {
        self.ev != 0.0
    }

    /// The factor the linear values of the image are multiplied by.
    fn scale(self) -> f32 {
        self.ev.exp2()
    }
}

/// The bloom: the light of the brightest pixels, spread around them, as a camera or an eye
/// sees a bright light.
///
/// The pixels brighter than the `threshold`, after the exposure, give the part of their light
/// above it, blurred at several sizes, from a few pixels to a large part of the screen, and
/// added back to the image, times the `intensity` and the `color`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bloom {
    /// How much of the light that blooms is added to the image. `0.0` by default, which turns
    /// the bloom off; `1.0` adds all of it.
    pub intensity: f32,
    /// The brightness from which a pixel blooms: its brightest channel, in linear values, after
    /// the exposure. `1.0` by default, so that only the pixels brighter than white bloom; `0.0`
    /// makes every pixel bloom.
    pub threshold: f32,
    /// How gradually the pixels start to bloom below the threshold, from `0.0`, a hard cut at
    /// the threshold, to `1.0`, from black. `0.5` by default: from half the threshold.
    pub soft_knee: f32,
    /// How far the light spreads, from `0.0`, a few pixels, to `1.0`, mostly a large part of the
    /// screen. `0.7` by default.
    pub scatter: f32,
    /// The colour the light that blooms is multiplied by, in sRGB, as in an image. White by
    /// default.
    pub color: [u8; 3],
}

impl Default for Bloom {
    /// A bloom turned off, of intensity `0.0`, with the other settings ready for when it is
    /// turned on.
    fn default() -> Self {
        Self {
            intensity: 0.0,
            threshold: DEFAULT_THRESHOLD,
            soft_knee: DEFAULT_SOFT_KNEE,
            scatter: DEFAULT_SCATTER,
            color: WHITE,
        }
    }
}

impl Bloom {
    /// Whether it adds light to the image.
    pub(crate) fn is_on(&self) -> bool {
        self.intensity > 0.0
    }

    /// How far the light spreads, kept between `0.0` and `1.0`.
    pub(crate) fn scatter(&self) -> f64 {
        f64::from(self.scatter.clamp(0.0, 1.0))
    }
}

/// The colour grading: the changes to the colours of the image, in HDR, before the
/// tonemapping, which give a scene its tone.
///
/// The changes are made in this order: the white balance (`temperature` and `tint`), the colour
/// `filter`, the `contrast`, the `saturation`, then the `gain`, the `lift` and the `gamma`. The
/// default settings change nothing, and turn it off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorGrading {
    /// The white balance, from `-1.0`, a cooler, bluer image, to `1.0`, a warmer, more orange
    /// one. `0.0` by default.
    pub temperature: f32,
    /// The white balance, from `-1.0`, a greener image, to `1.0`, a more magenta one. `0.0` by
    /// default.
    pub tint: f32,
    /// The colour the image is multiplied by, in sRGB, as in an image. White by default.
    pub filter: [u8; 3],
    /// How far the colours move away from a middle grey, `0.18` in linear values, which stays
    /// as it is: from `-1.0`, every colour that grey, to `1.0`, twice the contrast. `0.0` by
    /// default.
    pub contrast: f32,
    /// How colourful the image is, from `-1.0`, grey, to `1.0`, twice as colourful. `0.0` by
    /// default.
    pub saturation: f32,
    /// What is added to the red, green and blue channels, which brightens the dark colours as
    /// much as the bright ones. `[0.0; 3]` by default.
    pub lift: [f32; 3],
    /// The power the red, green and blue channels are raised to the inverse of, after the
    /// lift: above `1.0`, the dark colours brighten. Kept above `0.01`. `[1.0; 3]` by default.
    pub gamma: [f32; 3],
    /// What the red, green and blue channels are multiplied by, before the lift. `[1.0; 3]` by
    /// default.
    pub gain: [f32; 3],
}

impl Default for ColorGrading {
    /// A colour grading that changes nothing, and is turned off.
    fn default() -> Self {
        Self {
            temperature: 0.0,
            tint: 0.0,
            filter: WHITE,
            contrast: 0.0,
            saturation: 0.0,
            lift: [0.0; 3],
            gamma: [1.0; 3],
            gain: [1.0; 3],
        }
    }
}

impl ColorGrading {
    /// Whether it changes the colours.
    pub(crate) fn is_on(&self) -> bool {
        *self != Self::default()
    }
}

/// The vignette: the edges of the screen fading towards a colour, darker in the corners, after
/// the tonemapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vignette {
    /// How far the vignette reaches into the screen, from `0.0`: the corners take its colour
    /// entirely from about `0.47`, the middles of the sides from about `0.67`. `0.0` by default,
    /// which turns it off.
    pub intensity: f32,
    /// How gradually it fades in from the centre, above `0.0`. `0.2` by default; a larger value
    /// darkens more of the screen.
    pub smoothness: f32,
    /// The colour the edges fade towards, in sRGB, as in an image. Black by default.
    pub color: [u8; 3],
}

impl Default for Vignette {
    /// A vignette turned off, of intensity `0.0`, fading towards black when it is turned on.
    fn default() -> Self {
        Self {
            intensity: 0.0,
            smoothness: DEFAULT_SMOOTHNESS,
            color: BLACK,
        }
    }
}

impl Vignette {
    /// Whether it darkens the edges.
    pub(crate) fn is_on(&self) -> bool {
        self.intensity > 0.0
    }
}

/// The effects turned on in [`PostUniform::flags`], `FLAG_*` in `post.wgsl`.
pub(crate) mod flags {
    /// The exposure scales the image.
    pub(crate) const EXPOSURE: u32 = 1;
    /// The bloom is added to the image.
    pub(crate) const BLOOM: u32 = 2;
    /// The colour grading changes the colours.
    pub(crate) const GRADING: u32 = 4;
    /// The vignette darkens the edges.
    pub(crate) const VIGNETTE: u32 = 8;
}

/// How much the vignette reaches into the screen at an intensity of `1.0`: the corners, half a
/// screen from the centre along both axes, then take its colour entirely, as in Unity.
const VIGNETTE_REACH: f32 = 3.0;
/// The power the falloff of the vignette is raised to, for a smoothness of `1.0`, as in Unity.
const VIGNETTE_POWER: f32 = 5.0;
/// The smallest smoothness of the vignette: a power of `0.0` would not fade at all.
const MIN_VIGNETTE_SMOOTHNESS: f32 = 0.01;
/// The smallest gamma of the colour grading: its inverse is the power of the channels, which a
/// gamma of `0.0` would make infinite.
const MIN_GAMMA: f32 = 0.01;

/// The CIE `x` chromaticity of the D65 white point, the white of sRGB.
const D65_X: f32 = 0.312_71;
/// How far a temperature or a tint of `1.0` or `-1.0` moves the white point, as in Unity:
/// `100 / 65`.
const BALANCE_SCALE: f32 = 100.0 / 65.0;
/// How far the white point moves along `x` per unit of temperature, towards the blue for a
/// warmer image.
const WARMER_X_STEP: f32 = 0.05;
/// The same, towards the orange for a cooler image: the daylight locus is longer that way.
const COOLER_X_STEP: f32 = 0.1;
/// How far the white point moves along `y` per unit of tint.
const TINT_Y_STEP: f32 = 0.05;
/// The CIE daylight locus, `y = A x² + B x + C`, which the temperature moves the white point
/// along, as in Unity.
const DAYLIGHT_A: f32 = -3.0;
const DAYLIGHT_B: f32 = 2.87;
const DAYLIGHT_C: f32 = -0.275_095_07;

/// From the linear values of sRGB to CIE XYZ, by rows.
const SRGB_TO_XYZ: [[f32; 3]; 3] = [
    [0.412_456_4, 0.357_576_1, 0.180_437_5],
    [0.212_672_9, 0.715_152_2, 0.072_175],
    [0.019_333_9, 0.119_192, 0.950_304_1],
];
/// From CIE XYZ to the LMS cone responses of the CAT02 chromatic adaptation, by rows.
const XYZ_TO_LMS: [[f32; 3]; 3] = [
    [0.7328, 0.4296, -0.1624],
    [-0.7036, 1.6975, 0.0061],
    [0.0030, 0.0136, 0.9834],
];

/// The settings of the post-processing of a frame, as the shaders read them from their uniform
/// buffer: `Post` in `post.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct PostUniform {
    /// The effects turned on, from [`flags`].
    flags: u32,
    /// The factor of the exposure.
    exposure: f32,
    /// The threshold of the bloom.
    threshold: f32,
    /// The width of the soft knee of the bloom, below its threshold, in linear values.
    knee: f32,
    /// The linear colour of the bloom, times its intensity, then `0.0`.
    bloom: [f32; 4],
    /// The white balance, then the colour filter, as one matrix, by columns, each followed by
    /// `0.0`.
    balance: [[f32; 4]; 3],
    /// The power of the contrast around the middle grey.
    contrast: f32,
    /// The factor of the saturation.
    saturation: f32,
    /// How much the vignette reaches into the screen.
    vignette_reach: f32,
    /// The power of the falloff of the vignette.
    vignette_power: f32,
    /// The lift, then `0.0`.
    lift: [f32; 4],
    /// The inverse of the gamma, then `0.0`.
    inverse_gamma: [f32; 4],
    /// The gain, then `0.0`.
    gain: [f32; 4],
    /// The linear colour of the vignette, then `0.0`.
    vignette_color: [f32; 4],
}

impl PostUniform {
    /// The uniform of `post`.
    pub(crate) fn new(post: &PostProcess) -> Self {
        let PostProcess {
            exposure,
            bloom,
            color_grading: grading,
            vignette,
        } = post;
        let flags = [
            (exposure.is_on(), flags::EXPOSURE),
            (bloom.is_on(), flags::BLOOM),
            (grading.is_on(), flags::GRADING),
            (vignette.is_on(), flags::VIGNETTE),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .fold(0, |flags, (_, flag)| flags | flag);
        let threshold = bloom.threshold.max(0.0);
        let balance = Mat3::from_diagonal(linear(grading.filter))
            * white_balance(grading.temperature, grading.tint);
        let with_zero = |vector: [f32; 3]| [vector[0], vector[1], vector[2], 0.0];
        Self {
            flags,
            exposure: exposure.scale(),
            threshold,
            knee: threshold * bloom.soft_knee.clamp(0.0, 1.0),
            bloom: with_zero((linear(bloom.color) * bloom.intensity).into()),
            balance: balance.to_cols_array_2d().map(with_zero),
            contrast: 1.0 + grading.contrast,
            saturation: 1.0 + grading.saturation,
            vignette_reach: vignette.intensity * VIGNETTE_REACH,
            vignette_power: vignette.smoothness.max(MIN_VIGNETTE_SMOOTHNESS) * VIGNETTE_POWER,
            lift: with_zero(grading.lift),
            inverse_gamma: with_zero(grading.gamma.map(|gamma| gamma.max(MIN_GAMMA).recip())),
            gain: with_zero(grading.gain),
            vignette_color: with_zero(linear(vignette.color).into()),
        }
    }

    /// The effects turned on, from [`flags`].
    pub(crate) fn flags(&self) -> u32 {
        self.flags
    }
}

/// The linear values of the sRGB colour `color`.
fn linear(color: [u8; 3]) -> Vec3 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a linear channel of an sRGB byte is between 0 and 1, which `f32` holds"
    )]
    let channels = color.map(|channel| srgb_to_linear(channel) as f32);
    Vec3::from_array(channels)
}

/// The matrix that changes the white balance of linear sRGB colours by `temperature` and
/// `tint`, as Unity does: the white point moves along the daylight locus by the temperature, and
/// across it by the tint, and the colours are adapted from it to the white of sRGB, in the LMS
/// space of CAT02. A temperature and a tint of `0.0` give the identity.
pub(crate) fn white_balance(temperature: f32, tint: f32) -> Mat3 {
    let to_lms = Mat3::from_cols_array_2d(&XYZ_TO_LMS).transpose();
    let srgb_to_lms = to_lms * Mat3::from_cols_array_2d(&SRGB_TO_XYZ).transpose();
    let white = |temperature: f32, tint: f32| {
        let step = if temperature < 0.0 {
            COOLER_X_STEP
        } else {
            WARMER_X_STEP
        };
        let x = D65_X - temperature * BALANCE_SCALE * step;
        let y =
            DAYLIGHT_A * x * x + DAYLIGHT_B * x + DAYLIGHT_C + tint * BALANCE_SCALE * TINT_Y_STEP;
        // The colour of chromaticity `(x, y)` and of luminance `1.0`.
        to_lms * Vec3::new(x / y, 1.0, (1.0 - x - y) / y)
    };
    let balance = white(0.0, 0.0) / white(temperature, tint);
    srgb_to_lms.inverse() * Mat3::from_diagonal(balance) * srgb_to_lms
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bloom::BLOOM_SHADER;
    use crate::hdr::TONEMAP_SHADER;

    #[test]
    fn the_defaults_turn_every_effect_off() {
        assert_eq!(PostUniform::new(&PostProcess::default()).flags(), 0);
    }

    #[test]
    fn each_effect_turns_on_its_flag() {
        let on = |post: PostProcess| PostUniform::new(&post).flags();
        let exposure = Exposure { ev: -0.5 };
        assert_eq!(
            on(PostProcess {
                exposure,
                ..PostProcess::default()
            }),
            flags::EXPOSURE
        );
        let bloom = Bloom {
            intensity: 0.3,
            ..Bloom::default()
        };
        assert_eq!(
            on(PostProcess {
                bloom,
                ..PostProcess::default()
            }),
            flags::BLOOM
        );
        let color_grading = ColorGrading {
            gamma: [1.0, 1.0, 1.2],
            ..ColorGrading::default()
        };
        assert_eq!(
            on(PostProcess {
                color_grading,
                ..PostProcess::default()
            }),
            flags::GRADING
        );
        let vignette = Vignette {
            intensity: 0.4,
            ..Vignette::default()
        };
        assert_eq!(
            on(PostProcess {
                vignette,
                ..PostProcess::default()
            }),
            flags::VIGNETTE
        );
        let all = PostProcess {
            exposure,
            bloom,
            color_grading,
            vignette,
        };
        assert_eq!(on(all), 0b1111);
    }

    #[test]
    fn the_exposure_doubles_the_image_per_stop() {
        assert_eq!(Exposure { ev: 1.0 }.scale(), 2.0);
        assert_eq!(Exposure { ev: -2.0 }.scale(), 0.25);
        assert_eq!(Exposure::default().scale(), 1.0);
    }

    #[test]
    fn a_neutral_white_balance_is_the_identity() {
        let identity = white_balance(0.0, 0.0);
        assert!(identity.abs_diff_eq(Mat3::IDENTITY, 1e-6), "{identity}");
    }

    #[test]
    fn a_warmer_white_balance_turns_white_orange() {
        let white = Vec3::ONE;
        let warm = white_balance(0.5, 0.0) * white;
        assert!(warm.x > 1.0 && warm.z < 1.0, "{warm}");
        let cool = white_balance(-0.5, 0.0) * white;
        assert!(cool.x < 1.0 && cool.z > 1.0, "{cool}");
        let magenta = white_balance(0.0, 0.5) * white;
        assert!(magenta.y < magenta.x && magenta.y < magenta.z, "{magenta}");
        let green = white_balance(0.0, -0.5) * white;
        assert!(green.y > green.x && green.y > green.z, "{green}");
    }

    #[test]
    fn the_shaders_share_the_flags() {
        for (name, value) in [
            ("FLAG_EXPOSURE", flags::EXPOSURE),
            ("FLAG_BLOOM", flags::BLOOM),
            ("FLAG_GRADING", flags::GRADING),
            ("FLAG_VIGNETTE", flags::VIGNETTE),
        ] {
            let constant = format!("const {name}: u32 = {value}u;");
            assert!(TONEMAP_SHADER.contains(&constant), "{constant}");
        }
        assert!(BLOOM_SHADER.starts_with(include_str!("post.wgsl")));
        assert!(TONEMAP_SHADER.contains(include_str!("post.wgsl")));
    }

    #[test]
    fn the_uniform_has_the_layout_of_the_shader() {
        // `Post` in `post.wgsl`: 4 scalars, a vector, a matrix of 3 columns of 16 bytes, 4
        // scalars and 4 vectors.
        assert_eq!(size_of::<PostUniform>(), 160);
    }
}
