//! The white balance, as Blender's *Color Balance* node does it in *White Point* mode: the white of a light of some
//! color temperature and tint, adapted to daylight's (ADR 0080).
//!
//! Each white is a point of the CIE 1960 *uv* diagram: on the Planckian locus at its temperature, interpolated in
//! Robertson's table of isotemperature lines, then moved across the locus, along its isotemperature line, by its
//! tint. Bradford's chromatic adaptation then takes one white to the other, in CIE XYZ, linear Rec. 709 colors
//! converted to it and back. Within 0.001 % of Blender 4.5 (`blender_white_balance.rs`).

use fresnel_core::math::{Mat3, Vec2, Vec3};

/// The temperature, in kelvins, of the white the picture is balanced towards, and the one that changes nothing:
/// daylight's, as Blender's node.
pub(super) const NEUTRAL_TEMPERATURE_K: f32 = 6500.0;
/// The tint of the white the picture is balanced towards, and the one that changes nothing: daylight's, as
/// Blender's node.
pub(super) const NEUTRAL_TINT: f32 = 10.0;

/// The temperatures, in kelvins, Blender's node takes: from a candle's to a blue sky's.
const TEMPERATURE_RANGE_K: (f32, f32) = (1800.0, 100_000.0);
/// The tints Blender's node takes.
const TINT_RANGE: (f32, f32) = (-150.0, 150.0);
/// How far a tint of 1 moves the white across the locus, in *uv*: Blender's scale, ±3,000 for a distance of 1.
const TINT_PER_UV: f32 = 3000.0;
/// Micro reciprocal degrees in a reciprocal kelvin: a temperature of *T* kelvins is 10⁶ / *T* mireds.
const MIREDS_PER_RECIPROCAL_KELVIN: f32 = 1e6;

/// One of Robertson's isotemperature lines: its temperature, in mireds, the point where it crosses the Planckian
/// locus, in CIE 1960 *uv*, and its slope, *dv* / *du*.
struct IsotemperatureLine {
    mired: f32,
    uv: Vec2,
    slope: f32,
}

impl IsotemperatureLine {
    const fn new(mired: f32, u: f32, v: f32, slope: f32) -> Self {
        Self {
            mired,
            uv: Vec2::new(u, v),
            slope,
        }
    }

    /// The line's direction, of length 1, pointing towards greater *u*.
    fn direction(&self) -> Vec2 {
        Vec2::new(1.0, self.slope).normalize()
    }
}

/// Robertson's isotemperature lines (A. R. Robertson, "Computation of Correlated Color Temperature and Distribution
/// Temperature", JOSA 58, 1968), as Wyszecki and Stiles tabulate them (*Color Science*, 2nd edition, 1982,
/// pp. 227–228), from infinite temperature (0 mireds) to 1,667 K, as Blender's node uses them.
const ISOTEMPERATURE_LINES: [IsotemperatureLine; 31] = [
    IsotemperatureLine::new(0.0, 0.18006, 0.26352, -0.24341),
    IsotemperatureLine::new(10.0, 0.18066, 0.26589, -0.25479),
    IsotemperatureLine::new(20.0, 0.18133, 0.26846, -0.26876),
    IsotemperatureLine::new(30.0, 0.18208, 0.27119, -0.28539),
    IsotemperatureLine::new(40.0, 0.18293, 0.27407, -0.30470),
    IsotemperatureLine::new(50.0, 0.18388, 0.27709, -0.32675),
    IsotemperatureLine::new(60.0, 0.18494, 0.28021, -0.35156),
    IsotemperatureLine::new(70.0, 0.18611, 0.28342, -0.37915),
    IsotemperatureLine::new(80.0, 0.18740, 0.28668, -0.40955),
    IsotemperatureLine::new(90.0, 0.18880, 0.28997, -0.44278),
    IsotemperatureLine::new(100.0, 0.19032, 0.29326, -0.47888),
    IsotemperatureLine::new(125.0, 0.19462, 0.30141, -0.58204),
    IsotemperatureLine::new(150.0, 0.19962, 0.30921, -0.70471),
    IsotemperatureLine::new(175.0, 0.20525, 0.31647, -0.84901),
    IsotemperatureLine::new(200.0, 0.21142, 0.32312, -1.0182),
    IsotemperatureLine::new(225.0, 0.21807, 0.32909, -1.2168),
    IsotemperatureLine::new(250.0, 0.22511, 0.33439, -1.4512),
    IsotemperatureLine::new(275.0, 0.23247, 0.33904, -1.7298),
    IsotemperatureLine::new(300.0, 0.24010, 0.34308, -2.0637),
    IsotemperatureLine::new(325.0, 0.24792, 0.34655, -2.4681),
    IsotemperatureLine::new(350.0, 0.25591, 0.34951, -2.9641),
    IsotemperatureLine::new(375.0, 0.26400, 0.35200, -3.5814),
    IsotemperatureLine::new(400.0, 0.27218, 0.35407, -4.3633),
    IsotemperatureLine::new(425.0, 0.28039, 0.35577, -5.3762),
    IsotemperatureLine::new(450.0, 0.28863, 0.35714, -6.7262),
    IsotemperatureLine::new(475.0, 0.29685, 0.35823, -8.5955),
    IsotemperatureLine::new(500.0, 0.30505, 0.35907, -11.324),
    IsotemperatureLine::new(525.0, 0.31320, 0.35968, -15.628),
    IsotemperatureLine::new(550.0, 0.32129, 0.36011, -23.325),
    IsotemperatureLine::new(575.0, 0.32931, 0.36038, -40.770),
    IsotemperatureLine::new(600.0, 0.33724, 0.36051, -116.45),
];

/// Linear Rec. 709 to CIE XYZ, white D65 (IEC 61966-2-1, sRGB's), as Blender's color management has it: by
/// columns, the XYZ of red, green and blue.
const REC709_TO_XYZ: Mat3 = Mat3::from_cols(
    Vec3::new(0.412_456_4, 0.212_672_9, 0.019_333_9),
    Vec3::new(0.357_576_1, 0.715_152_2, 0.119_192),
    Vec3::new(0.180_437_5, 0.072_175, 0.950_304_1),
);

/// Bradford's transform from CIE XYZ to the cones' responses it adapts in (Lam, 1985), by columns.
const BRADFORD: Mat3 = Mat3::from_cols(
    Vec3::new(0.8951, -0.7502, 0.0389),
    Vec3::new(0.2664, 1.7135, -0.0685),
    Vec3::new(-0.1614, 0.0367, 1.0296),
);

/// What multiplies a linear Rec. 709 color to balance the white of a light of `temperature_k` kelvins and `tint`
/// into daylight's ([`NEUTRAL_TEMPERATURE_K`], [`NEUTRAL_TINT`]): Blender's *Color Balance* in *White Point* mode,
/// its input white `temperature_k` and `tint`, its output white left at daylight's. Each is brought within the
/// node's range first.
pub(super) fn white_balance(temperature_k: f32, tint: f32) -> Mat3 {
    let from = white_point(
        temperature_k.clamp(TEMPERATURE_RANGE_K.0, TEMPERATURE_RANGE_K.1),
        tint.clamp(TINT_RANGE.0, TINT_RANGE.1),
    );
    let to = white_point(NEUTRAL_TEMPERATURE_K, NEUTRAL_TINT);
    REC709_TO_XYZ.inverse() * chromatic_adaptation(from, to) * REC709_TO_XYZ
}

/// The white of a light of `temperature_k` kelvins and `tint`, in CIE XYZ, of luminance 1.
fn white_point(temperature_k: f32, tint: f32) -> Vec3 {
    let last = ISOTEMPERATURE_LINES.len() - 1;
    let mired = (MIREDS_PER_RECIPROCAL_KELVIN / temperature_k).clamp(
        ISOTEMPERATURE_LINES[0].mired,
        ISOTEMPERATURE_LINES[last].mired,
    );
    // The first line at or past the temperature, after the first: the two around it.
    let index = ISOTEMPERATURE_LINES
        .iter()
        .position(|line| line.mired >= mired)
        .unwrap_or(last)
        .max(1);
    let (low, high) = (
        &ISOTEMPERATURE_LINES[index - 1],
        &ISOTEMPERATURE_LINES[index],
    );
    let along = (mired - low.mired) / (high.mired - low.mired);
    let on_locus = low.uv.lerp(high.uv, along);
    let across = low.direction().lerp(high.direction(), along).normalize();
    let uv = on_locus - across * tint / TINT_PER_UV;
    // CIE 1960 uv to xy, then to XYZ of luminance 1.
    let denominator = 2.0 * uv.x - 8.0 * uv.y + 4.0;
    let (x, y) = (3.0 * uv.x / denominator, 2.0 * uv.y / denominator);
    Vec3::new(x / y, 1.0, (1.0 - x - y) / y)
}

/// Bradford's adaptation of colors seen under the white `from` to the white `to`, both in CIE XYZ: in the cones'
/// responses, each scaled by the ratio of the two whites'.
fn chromatic_adaptation(from: Vec3, to: Vec3) -> Mat3 {
    let scale = (BRADFORD * to) / (BRADFORD * from);
    BRADFORD.inverse() * Mat3::from_diagonal(scale) * BRADFORD
}

#[cfg(test)]
#[path = "blender_white_balance.rs"]
mod blender_white_balance;

#[cfg(test)]
mod tests {
    use super::blender_white_balance::BLENDER_WHITE_BALANCE;
    use super::*;

    /// How far a matrix may differ from Blender's: on each color tried, a thousandth of its largest component.
    const TOLERANCE: f32 = 1e-3;

    /// Colors from 0 to 8, white, primaries, a brown and a bright magenta-ish one, the matrices tried on.
    const COLORS: [Vec3; 6] = [
        Vec3::ONE,
        Vec3::X,
        Vec3::Y,
        Vec3::Z,
        Vec3::new(0.5, 0.2, 0.1),
        Vec3::new(8.0, 0.5, 3.0),
    ];

    /// How far `ours` is from `blender`'s on the colors tried, relative to the largest component of Blender's.
    fn farthest(ours: Mat3, blender: Mat3) -> f32 {
        COLORS
            .iter()
            .map(|&color| {
                let expected = blender * color;
                (ours * color - expected).abs().max_element() / expected.abs().max_element()
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn white_balance_matches_blender_s_within_a_thousandth() {
        for blender in BLENDER_WHITE_BALANCE {
            let expected = Mat3::from_cols_array_2d(&blender.columns);
            let ours = white_balance(blender.temperature_k, blender.tint);
            let distance = farthest(ours, expected);
            assert!(
                distance < TOLERANCE,
                "{} K, tint {}: {distance}",
                blender.temperature_k,
                blender.tint
            );
        }
    }

    #[test]
    fn daylight_changes_nothing() {
        let neutral = white_balance(NEUTRAL_TEMPERATURE_K, NEUTRAL_TINT);
        assert!(neutral.abs_diff_eq(Mat3::IDENTITY, 1e-6), "{neutral:?}");
    }

    #[test]
    fn a_warm_light_is_balanced_into_a_colder_picture() {
        let candle = white_balance(TEMPERATURE_RANGE_K.0, NEUTRAL_TINT) * Vec3::ONE;
        assert!(candle.z > candle.x, "{candle}");
        // Beyond the node's range, as at its end.
        assert_eq!(
            white_balance(500.0, 400.0),
            white_balance(TEMPERATURE_RANGE_K.0, TINT_RANGE.1)
        );
    }
}
