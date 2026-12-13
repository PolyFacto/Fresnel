//! Half floats (IEEE 754 binary16), as the GPU's `Rgba16Float` textures hold them: written by the tables, read back
//! by their tests.

/// Bits of a single float's mantissa, and of a half float's.
const SINGLE_MANTISSA_BITS: u32 = 23;
const HALF_MANTISSA_BITS: u32 = 10;
/// The exponents' biases.
const SINGLE_BIAS: i32 = 127;
const HALF_BIAS: i32 = 15;
/// A half float's exponent field once all set: infinities and NaN.
const HALF_EXPONENT_MAX: u32 = 0x1f;
/// A single float's exponent field once all set.
const SINGLE_EXPONENT_MAX: u32 = 0xff;
/// The sign bit of a half float.
const HALF_SIGN: u16 = 0x8000;
/// Bits of a single float's mantissa a half float drops.
const DROPPED_BITS: u32 = SINGLE_MANTISSA_BITS - HALF_MANTISSA_BITS;
/// A quiet NaN's mantissa bit.
const HALF_QUIET_NAN: u16 = 1 << (HALF_MANTISSA_BITS - 1);

/// The half float nearest `value` (ties to even), infinite beyond the largest, 65,504.
pub(crate) fn to_f16_bits(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = if bits >> 31 == 1 { HALF_SIGN } else { 0 };
    let exponent = (bits >> SINGLE_MANTISSA_BITS) & SINGLE_EXPONENT_MAX;
    let mantissa = bits & ((1 << SINGLE_MANTISSA_BITS) - 1);
    let infinity = (HALF_EXPONENT_MAX << HALF_MANTISSA_BITS) as u16;
    if exponent == SINGLE_EXPONENT_MAX {
        return sign | infinity | if mantissa == 0 { 0 } else { HALF_QUIET_NAN };
    }
    let half_exponent = exponent as i32 - SINGLE_BIAS + HALF_BIAS;
    if half_exponent >= HALF_EXPONENT_MAX as i32 {
        return sign | infinity;
    }
    if half_exponent <= 0 {
        // Below the smallest normal half float: a subnormal one, its implicit leading 1 shifted into the mantissa.
        let shift = DROPPED_BITS + 1 + half_exponent.unsigned_abs();
        if shift > SINGLE_MANTISSA_BITS + 1 {
            return sign;
        }
        let full = mantissa | (1 << SINGLE_MANTISSA_BITS);
        return sign | rounded(full, shift) as u16;
    }
    // A carry out of the mantissa rounds up into the exponent, as it should.
    let unrounded = ((half_exponent as u32) << SINGLE_MANTISSA_BITS) | mantissa;
    sign | rounded(unrounded, DROPPED_BITS) as u16
}

/// `value` shifted right by `shift` bits, rounded to the nearest, ties to even.
fn rounded(value: u32, shift: u32) -> u32 {
    let kept = value >> shift;
    let remainder = value & ((1 << shift) - 1);
    let halfway = 1 << (shift - 1);
    if remainder > halfway || (remainder == halfway && kept & 1 == 1) {
        kept + 1
    } else {
        kept
    }
}

/// The value of the half float `bits`.
#[cfg(test)]
pub(crate) fn from_f16_bits(bits: u16) -> f32 {
    let sign = if bits & HALF_SIGN == 0 { 1.0 } else { -1.0 };
    let exponent = u32::from(bits >> HALF_MANTISSA_BITS) & HALF_EXPONENT_MAX;
    let mantissa = f32::from(bits & ((1 << HALF_MANTISSA_BITS) - 1));
    let unit = f32::from(1_u16 << HALF_MANTISSA_BITS);
    let magnitude = match exponent {
        0 => mantissa / unit * 2_f32.powi(1 - HALF_BIAS),
        HALF_EXPONENT_MAX if mantissa == 0.0 => f32::INFINITY,
        HALF_EXPONENT_MAX => f32::NAN,
        _ => (1.0 + mantissa / unit) * 2_f32.powi(exponent as i32 - HALF_BIAS),
    };
    sign * magnitude
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_values_keep_their_bits() {
        for (value, bits) in [
            (0.0, 0x0000),
            (-0.0, 0x8000),
            (1.0, 0x3c00),
            (-2.0, 0xc000),
            (0.5, 0x3800),
            (65_504.0, 0x7bff),
            (2_f32.powi(-14), 0x0400),
            (2_f32.powi(-24), 0x0001),
        ] {
            assert_eq!(to_f16_bits(value), bits, "{value}");
            assert_eq!(
                from_f16_bits(bits).to_bits(),
                value.to_bits(),
                "{bits:#06x}"
            );
        }
    }

    #[test]
    fn values_round_to_the_nearest_ties_to_even() {
        let step = 2_f32.powi(-10);
        assert_eq!(to_f16_bits(1.0 + 0.5 * step), 0x3c00, "tie to even, down");
        assert_eq!(to_f16_bits(1.0 + 1.5 * step), 0x3c02, "tie to even, up");
        assert_eq!(to_f16_bits(1.0 + 0.6 * step), 0x3c01);
        assert_eq!(
            to_f16_bits(2.0 - 0.4 * step),
            0x4000,
            "the carry reaches the exponent"
        );
        assert_eq!(to_f16_bits(2_f32.powi(-25) * 1.5), 0x0001, "subnormal, up");
        assert_eq!(to_f16_bits(2_f32.powi(-26)), 0x0000, "too small");
    }

    #[test]
    fn beyond_the_range_are_infinities_and_nan() {
        assert_eq!(to_f16_bits(70_000.0), 0x7c00);
        assert_eq!(to_f16_bits(f32::NEG_INFINITY), 0xfc00);
        assert!(from_f16_bits(to_f16_bits(f32::NAN)).is_nan());
        assert_eq!(from_f16_bits(0x7c00), f32::INFINITY);
    }

    #[test]
    fn every_value_rounds_within_half_a_step() {
        for index in 0..10_000 {
            let value = 1e-4 * 1.0013_f32.powi(index);
            let back = from_f16_bits(to_f16_bits(value));
            assert!(
                (back - value).abs() <= value * 2_f32.powi(-11),
                "{value} {back}"
            );
        }
    }
}
