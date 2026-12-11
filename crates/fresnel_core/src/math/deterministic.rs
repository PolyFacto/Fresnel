//! Transcendental functions that give the same result, to the last bit, on every machine: what simulation code and
//! gameplay scripts call instead of the standard library's `sin`, `exp`, `powf`… (ADR 0056, ADR 0060).
//!
//! The standard library's versions come from each platform's C library (MSVC on Windows, glibc on Linux), which
//! may round their last bit differently: a ball pushed by a force computed with them would come to rest at
//! different points on different machines. These are built from `+`, `−`, `×`, `÷`, `sqrt`, comparisons and
//! exact operations on the bits only, which IEEE 754 rounds the same everywhere; Rust never fuses or reorders
//! them.
//!
//! They work on `f64`, Luau's numbers. Accuracy, checked against the standard library by the tests: within a few
//! units in the last place for `sin`, `cos`, `tan`, `atan`, `atan2`, `exp` and `ln` (on `|x|` up to about a million
//! for the circular functions, whose argument reduction then loses precision); within `1e-13`, relative, for the
//! others, which are built from those.
//!
//! The polynomial coefficients and the structure of the argument reductions are those of fdlibm, whose notice
//! follows:
//!
//! > Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//! >
//! > Developed at SunPro, a Sun Microsystems, Inc. business.
//! > Permission to use, copy, modify, and distribute this software is freely granted, provided that this notice
//! > is preserved.

// fdlibm's constants are written as fdlibm writes them, digits beyond a `f64`'s included, so that they can be
// checked against its sources; the compiler rounds them to the same `f64`.
#![allow(clippy::excessive_precision)]

use std::f64::consts::{FRAC_2_PI, FRAC_PI_2, FRAC_PI_4, LOG2_E, LOG10_E, PI};

/// The three parts of π/2 the circular functions' argument is reduced by: each has few enough bits that its
/// product by a multiple of π/2 below 2²⁰ is exact.
const FRAC_PI_2_PARTS: [f64; 3] = [
    1.570_796_326_734_125_614_17,
    6.077_100_506_303_965_976_6e-11,
    2.022_266_248_711_166_455_8e-21,
];
/// 2/π, to find the multiple of π/2 nearest an angle.
/// Coefficients of sine's polynomial on [−π/4, π/4], after `x`: `x + x³·(S1 + x²·(S2 + …))`.
const SIN: [f64; 6] = [
    -1.666_666_666_666_663_243_48e-1,
    8.333_333_333_322_489_461_24e-3,
    -1.984_126_982_985_794_931_34e-4,
    2.755_731_370_707_006_767_89e-6,
    -2.505_076_025_340_686_341_95e-8,
    1.589_690_995_211_550_102_21e-10,
];
/// Coefficients of cosine's polynomial on [−π/4, π/4], after `1 − x²/2`.
const COS: [f64; 6] = [
    4.166_666_666_666_660_190_37e-2,
    -1.388_888_888_887_410_957_49e-3,
    2.480_158_728_947_672_941_78e-5,
    -2.755_731_435_139_066_330_35e-7,
    2.087_572_321_298_174_827_90e-9,
    -1.135_964_755_778_819_482_65e-11,
];
/// Arctangents of 0.5, 1, 1.5 and infinity, each as a high and a low part: the points `atan` reduces its argument
/// around.
const ATAN_HIGH: [f64; 4] = [
    4.636_476_090_008_060_935_15e-1,
    FRAC_PI_4,
    9.827_937_232_473_290_540_82e-1,
    FRAC_PI_2,
];
const ATAN_LOW: [f64; 4] = [
    2.269_877_745_296_168_709_24e-17,
    3.061_616_997_868_383_017_93e-17,
    1.390_331_103_123_099_845_16e-17,
    6.123_233_995_736_766_035_87e-17,
];
/// Coefficients of the arctangent's polynomial in `x²`, on [−7/16, 7/16].
const ATAN: [f64; 11] = [
    3.333_333_333_333_293_180_27e-1,
    -1.999_999_999_987_648_324_76e-1,
    1.428_571_427_250_346_637_11e-1,
    -1.111_111_040_546_235_578_80e-1,
    9.090_887_133_436_506_561_96e-2,
    -7.691_876_205_044_829_994_95e-2,
    6.661_073_137_387_531_206_69e-2,
    -5.833_570_133_790_573_486_45e-2,
    4.976_877_994_615_932_360_17e-2,
    -3.653_157_274_421_691_552_70e-2,
    1.628_582_011_536_578_236_23e-2,
];
/// The part of π a double cannot hold: π = `PI` + `PI_LOW`, nearly.
const PI_LOW: f64 = 1.224_646_799_147_353_177_2e-16;
/// ln 2, as a high part whose products by small integers are exact, and the rest.
const LN_2_HIGH: f64 = 6.931_471_803_691_238_164_90e-1;
const LN_2_LOW: f64 = 1.908_214_929_270_587_700_02e-10;
/// Above it, `exp` overflows to infinity; below the other, it underflows to zero.
const EXP_OVERFLOW: f64 = 7.097_827_128_933_839_730_96e2;
const EXP_UNDERFLOW: f64 = -7.451_332_191_019_411_084_20e2;
/// Coefficients of the rational approximation `exp` uses on [−ln 2 / 2, ln 2 / 2].
const EXP: [f64; 5] = [
    1.666_666_666_666_660_190_37e-1,
    -2.777_777_777_701_559_338_42e-3,
    6.613_756_321_437_934_361_17e-5,
    -1.653_390_220_546_525_153_90e-6,
    4.138_136_797_057_238_460_39e-8,
];
/// Coefficients of the logarithm's polynomial.
const LN: [f64; 7] = [
    6.666_666_666_666_735_130e-1,
    3.999_999_999_940_941_908e-1,
    2.857_142_874_366_239_149e-1,
    2.222_219_843_214_978_396e-1,
    1.818_357_216_161_805_012e-1,
    1.531_383_769_920_937_332e-1,
    1.479_819_860_511_658_591e-1,
];
/// Below this magnitude, `sinh` and `tanh` sum their series instead of subtracting exponentials, which would
/// cancel.
const HYPERBOLIC_SERIES_LIMIT: f64 = 0.5;
/// Terms of `sinh`'s series summed below [`HYPERBOLIC_SERIES_LIMIT`]: the next is below the last bit.
const SINH_SERIES_TERMS: u32 = 8;
/// Above this magnitude, `tanh` is ±1 to the last bit.
const TANH_SATURATION: f64 = 22.0;
/// Bits of a double's significand, and the bias of its exponent.
const SIGNIFICAND_BITS: u32 = 52;
const EXPONENT_BIAS: i32 = 1023;
/// Exponents of the largest and smallest normal doubles.
const MAX_EXPONENT: i32 = 1023;
const MIN_EXPONENT: i32 = -1022;
/// 2⁵⁴: scales a subnormal number into the normal range, exactly.
const SUBNORMAL_SCALE: f64 = 18_014_398_509_481_984.0;
/// Exponents of 2 beyond which an integer power is computed through `exp` and `ln` rather than by squaring.
const MAX_SQUARED_POWER: f64 = 2_147_483_648.0;

/// The sine of `x`, in radians.
#[must_use]
pub fn sin(x: f64) -> f64 {
    let (quadrant, reduced) = reduce_quarter_turns(x);
    match quadrant {
        0 => kernel_sin(reduced),
        1 => kernel_cos(reduced),
        2 => -kernel_sin(reduced),
        _ => -kernel_cos(reduced),
    }
}

/// The cosine of `x`, in radians.
#[must_use]
pub fn cos(x: f64) -> f64 {
    let (quadrant, reduced) = reduce_quarter_turns(x);
    match quadrant {
        0 => kernel_cos(reduced),
        1 => -kernel_sin(reduced),
        2 => -kernel_cos(reduced),
        _ => kernel_sin(reduced),
    }
}

/// The tangent of `x`, in radians.
#[must_use]
pub fn tan(x: f64) -> f64 {
    let (quadrant, reduced) = reduce_quarter_turns(x);
    let (sine, cosine) = (kernel_sin(reduced), kernel_cos(reduced));
    if quadrant % 2 == 0 {
        sine / cosine
    } else {
        -cosine / sine
    }
}

/// The arcsine of `x`, in radians, in [−π/2, π/2]; NaN outside [−1, 1].
#[must_use]
pub fn asin(x: f64) -> f64 {
    if x.abs() > 1.0 {
        return f64::NAN;
    }
    atan2(x, ((1.0 - x) * (1.0 + x)).sqrt())
}

/// The arccosine of `x`, in radians, in [0, π]; NaN outside [−1, 1].
#[must_use]
pub fn acos(x: f64) -> f64 {
    if x.abs() > 1.0 {
        return f64::NAN;
    }
    atan2(((1.0 - x) * (1.0 + x)).sqrt(), x)
}

/// The arctangent of `x`, in radians, in [−π/2, π/2].
#[must_use]
pub fn atan(x: f64) -> f64 {
    /// Magnitudes the argument is reduced at, around 0.5, 1, 1.5 and infinity.
    const SMALL: f64 = 0.4375;
    const NEAR_HALF: f64 = 0.6875;
    const NEAR_ONE: f64 = 1.1875;
    const NEAR_ONE_AND_HALF: f64 = 2.4375;
    /// Below it, the arctangent is `x` to the last bit; above the other, π/2.
    const TINY: f64 = 7.450_580_596_923_828e-9;
    const HUGE: f64 = 7.378_697_629_483_821e19;
    if x.is_nan() {
        return x;
    }
    let magnitude = x.abs();
    if magnitude >= HUGE {
        return (ATAN_HIGH[3] + ATAN_LOW[3]).copysign(x);
    }
    if magnitude < TINY {
        return x;
    }
    let (point, t) = if magnitude < SMALL {
        (None, magnitude)
    } else if magnitude < NEAR_HALF {
        (Some(0), (2.0 * magnitude - 1.0) / (2.0 + magnitude))
    } else if magnitude < NEAR_ONE {
        (Some(1), (magnitude - 1.0) / (magnitude + 1.0))
    } else if magnitude < NEAR_ONE_AND_HALF {
        (Some(2), (magnitude - 1.5) / (1.0 + 1.5 * magnitude))
    } else {
        (Some(3), -1.0 / magnitude)
    };
    let z = t * t;
    let w = z * z;
    let odd = z
        * (ATAN[0] + w * (ATAN[2] + w * (ATAN[4] + w * (ATAN[6] + w * (ATAN[8] + w * ATAN[10])))));
    let even = w * (ATAN[1] + w * (ATAN[3] + w * (ATAN[5] + w * (ATAN[7] + w * ATAN[9]))));
    let result = match point {
        None => t - t * (odd + even),
        Some(point) => ATAN_HIGH[point] - ((t * (odd + even) - ATAN_LOW[point]) - t),
    };
    result.copysign(x)
}

/// The angle of the point `(x, y)` from the X axis, in radians, in [−π, π], as the standard `atan2`.
#[must_use]
pub fn atan2(y: f64, x: f64) -> f64 {
    /// Beyond this many powers of two between `y` and `x`, the angle is π/2 or 0 to the last bit.
    const EXPONENT_GAP: i32 = 60;
    if x.is_nan() || y.is_nan() {
        return x + y;
    }
    if y == 0.0 {
        return if x.is_sign_positive() {
            y
        } else {
            PI.copysign(y)
        };
    }
    if x == 0.0 {
        return FRAC_PI_2.copysign(y);
    }
    if x.is_infinite() {
        let angle = match (y.is_infinite(), x > 0.0) {
            (true, true) => FRAC_PI_4,
            (true, false) => 3.0 * FRAC_PI_4,
            (false, true) => 0.0,
            (false, false) => PI,
        };
        return angle.copysign(y);
    }
    if y.is_infinite() {
        return FRAC_PI_2.copysign(y);
    }
    let gap = exponent(y) - exponent(x);
    let angle = if gap > EXPONENT_GAP {
        FRAC_PI_2 + 0.5 * PI_LOW
    } else if x < 0.0 && gap < -EXPONENT_GAP {
        0.0
    } else {
        atan((y / x).abs())
    };
    match (x > 0.0, y > 0.0) {
        (true, true) => angle,
        (true, false) => -angle,
        (false, true) => PI - (angle - PI_LOW),
        (false, false) => (angle - PI_LOW) - PI,
    }
}

/// e raised to `x`.
#[must_use]
pub fn exp(x: f64) -> f64 {
    /// Below it, `1 + x` is exact to the last bit.
    const TINY: f64 = 3.725_290_298_461_914e-9;
    if x.is_nan() {
        return x;
    }
    if x > EXP_OVERFLOW {
        return f64::INFINITY;
    }
    if x < EXP_UNDERFLOW {
        return 0.0;
    }
    let magnitude = x.abs();
    if magnitude < TINY {
        return 1.0 + x;
    }
    // x = k·ln 2 + r, |r| ≤ ln 2 / 2, then e^x = 2^k · e^r.
    let (power, high, low) = if magnitude > 0.5 * LN_2_HIGH {
        let power = (LOG2_E * x).round();
        (power, x - power * LN_2_HIGH, power * LN_2_LOW)
    } else {
        (0.0, x, 0.0)
    };
    let r = high - low;
    let t = r * r;
    let c = r - t * (EXP[0] + t * (EXP[1] + t * (EXP[2] + t * (EXP[3] + t * EXP[4]))));
    if power == 0.0 {
        return 1.0 - ((r * c) / (c - 2.0) - r);
    }
    let y = 1.0 - ((low - (r * c) / (2.0 - c)) - high);
    // An integer of at most 1,075 in magnitude, from the bounds above.
    scale_by_power_of_two(y, power as i32)
}

/// The natural logarithm of `x`: NaN below zero, minus infinity at zero.
#[must_use]
pub fn ln(x: f64) -> f64 {
    /// Upper 32 bits of √2 / 2's significand and exponent: the significand is kept in [√2 / 2, √2).
    const HALF_SQRT_2_HIGH: u32 = 0x3fe6_a09e;
    const ONE_HIGH: u32 = 0x3ff0_0000;
    const SIGNIFICAND_HIGH_MASK: u32 = 0x000f_ffff;
    const LOW_MASK: u64 = 0xffff_ffff;
    if x.is_nan() || x == f64::INFINITY {
        return x;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x < 0.0 {
        return f64::NAN;
    }
    if x == 1.0 {
        return 0.0;
    }
    let (x, mut power) = if x < f64::MIN_POSITIVE {
        (x * SUBNORMAL_SCALE, -54)
    } else {
        (x, 0)
    };
    // x = 2^k · m, m in [√2 / 2, √2): k from the exponent, rounded so that m stays in that range.
    let bits = x.to_bits();
    let high = ((bits >> 32) as u32).wrapping_add(ONE_HIGH - HALF_SQRT_2_HIGH);
    power += (high >> 20) as i32 - EXPONENT_BIAS;
    let high = (high & SIGNIFICAND_HIGH_MASK) + HALF_SQRT_2_HIGH;
    let significand = f64::from_bits((u64::from(high) << 32) | (bits & LOW_MASK));
    let f = significand - 1.0;
    let half_square = 0.5 * f * f;
    let s = f / (2.0 + f);
    let z = s * s;
    let w = z * z;
    let odd = w * (LN[1] + w * (LN[3] + w * LN[5]));
    let even = z * (LN[0] + w * (LN[2] + w * (LN[4] + w * LN[6])));
    let power = f64::from(power);
    s * (half_square + odd + even) + power * LN_2_LOW - half_square + f + power * LN_2_HIGH
}

/// The base-2 logarithm of `x`, exact at powers of two.
#[must_use]
pub fn log2(x: f64) -> f64 {
    if x > 0.0
        && x.is_finite()
        && x >= f64::MIN_POSITIVE
        && x.to_bits().trailing_zeros() >= SIGNIFICAND_BITS
    {
        return f64::from(exponent(x));
    }
    ln(x) * LOG2_E
}

/// The base-10 logarithm of `x`, exact at powers of ten that a double holds exactly (up to 10²²).
#[must_use]
pub fn log10(x: f64) -> f64 {
    /// Powers of ten a double holds exactly.
    const EXACT_POWERS: f64 = 22.0;
    let logarithm = ln(x) * LOG10_E;
    let nearest = logarithm.round();
    if (0.0..=EXACT_POWERS).contains(&nearest) && powi(10.0, nearest) == x {
        return nearest;
    }
    logarithm
}

/// `x` raised to `y`, with the standard `pow`'s special cases: exact for whole `y` up to 2³¹ in magnitude when the
/// result is (powers of small integers), within `1e-13`, relative, otherwise.
#[must_use]
pub fn pow(x: f64, y: f64) -> f64 {
    if y == 0.0 || x == 1.0 {
        return 1.0;
    }
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    let is_whole = y == y.trunc();
    if is_whole && y.abs() < MAX_SQUARED_POWER {
        return powi(x, y);
    }
    if x < 0.0 {
        if !is_whole {
            return f64::NAN;
        }
        // Whole and beyond 2³¹: even, from the guard above unless below 2⁵³, where its parity is checked.
        let magnitude = exp(y * ln(-x));
        return if (y * 0.5).trunc() == y * 0.5 {
            magnitude
        } else {
            -magnitude
        };
    }
    if x == 0.0 {
        return if y > 0.0 { 0.0 } else { f64::INFINITY };
    }
    exp(y * ln(x))
}

/// The hyperbolic sine of `x`.
#[must_use]
pub fn sinh(x: f64) -> f64 {
    if x.abs() < HYPERBOLIC_SERIES_LIMIT {
        return sinh_series(x);
    }
    let e = exp(x.abs());
    (0.5 * (e - 1.0 / e)).copysign(x)
}

/// The hyperbolic cosine of `x`.
#[must_use]
pub fn cosh(x: f64) -> f64 {
    let e = exp(x.abs());
    0.5 * (e + 1.0 / e)
}

/// The hyperbolic tangent of `x`.
#[must_use]
pub fn tanh(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x.abs() > TANH_SATURATION {
        return 1.0_f64.copysign(x);
    }
    if x.abs() < HYPERBOLIC_SERIES_LIMIT {
        return sinh_series(x) / cosh(x);
    }
    let e2 = exp(2.0 * x.abs());
    ((e2 - 1.0) / (e2 + 1.0)).copysign(x)
}

/// `x` reduced to [−π/4, π/4] by a whole number of quarter turns, and that number modulo 4.
fn reduce_quarter_turns(x: f64) -> (u8, f64) {
    if !x.is_finite() {
        return (0, f64::NAN);
    }
    if x.abs() <= FRAC_PI_4 {
        return (0, x);
    }
    let turns = (x * FRAC_2_PI).round();
    let [first, second, third] = FRAC_PI_2_PARTS;
    let reduced = ((x - turns * first) - turns * second) - turns * third;
    // `rem_euclid` of a whole number is exact; the quadrant is 0 to 3.
    (turns.rem_euclid(4.0) as u8, reduced)
}

/// Sine on [−π/4, π/4].
fn kernel_sin(x: f64) -> f64 {
    let z = x * x;
    let r = SIN[1] + z * (SIN[2] + z * (SIN[3] + z * (SIN[4] + z * SIN[5])));
    x + x * z * (SIN[0] + z * r)
}

/// Cosine on [−π/4, π/4].
fn kernel_cos(x: f64) -> f64 {
    let z = x * x;
    let r = z * (COS[0] + z * (COS[1] + z * (COS[2] + z * (COS[3] + z * (COS[4] + z * COS[5])))));
    let half_z = 0.5 * z;
    let w = 1.0 - half_z;
    w + (((1.0 - w) - half_z) + z * r)
}

/// `sinh(x)` by its series, for `|x|` below [`HYPERBOLIC_SERIES_LIMIT`].
fn sinh_series(x: f64) -> f64 {
    let square = x * x;
    let mut term = x;
    let mut sum = x;
    for n in 1..SINH_SERIES_TERMS {
        let n = f64::from(n);
        term *= square / ((2.0 * n) * (2.0 * n + 1.0));
        sum += term;
    }
    sum
}

/// `x` raised to the whole number `y`, below 2³¹ in magnitude, by squaring.
fn powi(x: f64, y: f64) -> f64 {
    // Whole and below 2³¹ in magnitude: fits.
    let mut remaining = y.abs() as u32;
    let mut base = x;
    let mut result = 1.0;
    while remaining > 0 {
        if remaining & 1 == 1 {
            result *= base;
        }
        base *= base;
        remaining >>= 1;
    }
    if y < 0.0 { 1.0 / result } else { result }
}

/// The exponent of the finite, non-zero `x`: `x` lies in [2^e, 2^(e+1)).
fn exponent(x: f64) -> i32 {
    let biased = ((x.to_bits() >> SIGNIFICAND_BITS) & 0x7ff) as i32;
    if biased == 0 {
        exponent(x * SUBNORMAL_SCALE) - 54
    } else {
        biased - EXPONENT_BIAS
    }
}

/// `x · 2^power`, exactly unless it overflows or becomes subnormal.
fn scale_by_power_of_two(mut x: f64, mut power: i32) -> f64 {
    let power_of_two =
        |power: i32| f64::from_bits(((EXPONENT_BIAS + power) as u64) << SIGNIFICAND_BITS);
    while power > MAX_EXPONENT {
        x *= power_of_two(MAX_EXPONENT);
        power -= MAX_EXPONENT;
    }
    while power < MIN_EXPONENT {
        // Two steps, so that the significand is rounded once, at the end.
        x *= power_of_two(MIN_EXPONENT) * SUBNORMAL_SCALE;
        power -= MIN_EXPONENT - 54;
    }
    x * power_of_two(power)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points the functions are checked at: from −`range` to `range`, in `count` steps that land on no round
    /// number.
    fn points(range: f64, count: u32) -> impl Iterator<Item = f64> {
        (0..=count).map(move |step| {
            -range + 2.0 * range * (f64::from(step) + 0.123_456_789) / f64::from(count)
        })
    }

    /// The largest error of `ours` against `reference` at `inputs`, relative to the reference's magnitude (or
    /// absolute below 1).
    fn largest_error(
        ours: impl Fn(f64) -> f64,
        reference: impl Fn(f64) -> f64,
        inputs: impl Iterator<Item = f64>,
    ) -> f64 {
        inputs
            .map(|x| {
                let (got, expected) = (ours(x), reference(x));
                (got - expected).abs() / expected.abs().max(1.0)
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn circular_functions_match_the_standard_library() {
        let tolerance = 4.0 * f64::EPSILON;
        for (range, count) in [(10.0, 100_000), (1.0e5, 100_000)] {
            assert!(
                largest_error(sin, f64::sin, points(range, count)) < tolerance,
                "sin over ±{range}"
            );
            assert!(
                largest_error(cos, f64::cos, points(range, count)) < tolerance,
                "cos over ±{range}"
            );
        }
        let tangent_error = largest_error(tan, f64::tan, points(1.5, 100_000));
        assert!(tangent_error < tolerance, "tan: {tangent_error}");
    }

    #[test]
    fn inverse_functions_match_the_standard_library() {
        let tolerance = 4.0 * f64::EPSILON;
        assert!(largest_error(atan, f64::atan, points(100.0, 100_000)) < tolerance);
        assert!(largest_error(asin, f64::asin, points(1.0, 100_000)) < 1.0e-13);
        assert!(largest_error(acos, f64::acos, points(1.0, 100_000)) < 1.0e-13);
        for y in points(5.0, 200) {
            let error = largest_error(|x| atan2(y, x), |x| y.atan2(x), points(5.0, 200));
            assert!(error < tolerance, "atan2 at y = {y}: {error}");
        }
    }

    #[test]
    fn exponentials_and_logarithms_match_the_standard_library() {
        let tolerance = 4.0 * f64::EPSILON;
        assert!(largest_error(exp, f64::exp, points(700.0, 100_000)) < tolerance);
        let positive = || points(1.0e6, 100_000).map(f64::abs);
        assert!(largest_error(ln, f64::ln, positive()) < tolerance);
        assert!(largest_error(log2, f64::log2, positive()) < 1.0e-13);
        assert!(largest_error(log10, f64::log10, positive()) < 1.0e-13);
        for (ours, reference) in [
            (sinh as fn(f64) -> f64, f64::sinh as fn(f64) -> f64),
            (cosh, f64::cosh),
            (tanh, f64::tanh),
        ] {
            assert!(largest_error(ours, reference, points(20.0, 100_000)) < 1.0e-13);
        }
        for base in [0.5, 2.0, 3.7, 10.0] {
            let error = largest_error(|y| pow(base, y), |y| base.powf(y), points(30.0, 10_000));
            assert!(error < 1.0e-13, "pow({base}, y): {error}");
        }
    }

    #[test]
    fn exact_cases_are_exact() {
        assert_eq!(sin(0.0), 0.0);
        assert_eq!(cos(0.0), 1.0);
        assert_eq!(exp(0.0), 1.0);
        assert_eq!(ln(1.0), 0.0);
        assert_eq!(log2(8.0), 3.0);
        assert_eq!(log2(0.25), -2.0);
        assert_eq!(log10(1000.0), 3.0);
        assert_eq!(pow(2.0, 10.0), 1024.0);
        assert_eq!(pow(-3.0, 3.0), -27.0);
        assert_eq!(pow(2.0, -2.0), 0.25);
        assert_eq!(pow(0.0, -1.0), f64::INFINITY);
        assert!(pow(-2.0, 0.5).is_nan());
        assert!(ln(-1.0).is_nan());
        assert!(asin(1.5).is_nan());
        assert_eq!(atan2(0.0, -1.0), PI);
        assert_eq!(atan2(1.0, 0.0), FRAC_PI_2);
        assert_eq!(exp(1000.0), f64::INFINITY);
        assert_eq!(exp(-1000.0), 0.0);
        assert_eq!(tanh(50.0), 1.0);
    }

    /// A fold of the bits of every function's results over many points: the same on every machine, compared on
    /// both CI runners (Windows and Linux), so a change to any last bit fails here.
    #[test]
    fn results_are_the_same_bits_on_every_machine() {
        let functions: [fn(f64) -> f64; 12] = [
            sin, cos, tan, asin, acos, atan, exp, ln, log2, log10, sinh, tanh,
        ];
        let mut fold = 0_u64;
        for function in functions {
            for x in points(4.0, 10_000) {
                fold = fold.rotate_left(5) ^ function(x).to_bits();
            }
        }
        for x in points(4.0, 1_000) {
            fold = fold.rotate_left(5) ^ atan2(x, 1.5 - x).to_bits() ^ pow(x.abs(), x).to_bits();
        }
        assert_eq!(fold, 0x041d_09e9_53f9_76ad, "{fold:#x}");
    }
}
