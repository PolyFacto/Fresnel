//! The generator of random numbers of the emitters: small, fast, and good enough for the look of
//! particles.

use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU64, Ordering};

use fresnel_math::Vec3;

/// The multiplier of the linear congruential step of PCG32.
const PCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
/// The increment of the linear congruential step of PCG32: any odd number picks a stream.
const PCG_INCREMENT: u64 = 1_442_695_040_888_963_407;
/// How far the state is shifted before the xorshift of the output of PCG32.
const PCG_XORSHIFT: u32 = 18;
/// How far the xorshifted state is shifted down to the 32 bits of the output of PCG32.
const PCG_OUTPUT_SHIFT: u32 = 27;
/// How far the state is shifted down to the rotation of the output of PCG32, its top 5 bits.
const PCG_ROTATION_SHIFT: u32 = 59;

/// The bits of a number kept for a float between `0.0` and `1.0`: the 24 bits of the mantissa of
/// an `f32`, so that every value is exact.
const UNIT_BITS: u32 = 24;
/// The value of one step of a float between `0.0` and `1.0`, `2^-24`.
const UNIT_STEP: f32 = 1.0 / 16_777_216.0;

/// The increment of the seeds handed to the emitters: the golden ratio in 64 bits, which spreads
/// consecutive seeds over the whole range.
const SEED_INCREMENT: u64 = 0x9E37_79B9_7F4A_7C15;
/// The multipliers and shifts of the mixing function of `SplitMix64`.
const MIX_MULTIPLIERS: [u64; 2] = [0xBF58_476D_1CE4_E5B9, 0x94D0_49BB_1331_11EB];
/// The shifts of the mixing function of `SplitMix64`.
const MIX_SHIFTS: [u32; 3] = [30, 27, 31];

/// The seed of the next emitter, so that two emitters never draw the same numbers.
static NEXT_SEED: AtomicU64 = AtomicU64::new(0);

/// A PCG32 generator: a 64-bit linear congruential state, and a permutation of it as the output.
///
/// It is a few instructions per number, has no bias worth seeing in particles, and does not need
/// a dependency.
#[derive(Clone, Debug)]
pub(crate) struct Random {
    state: u64,
}

impl Random {
    /// A generator whose seed differs from the one of every other generator made by this function.
    pub(crate) fn unique() -> Self {
        Self::new(NEXT_SEED.fetch_add(SEED_INCREMENT, Ordering::Relaxed))
    }

    /// A generator that draws the same numbers as any other generator of the same `seed`.
    pub(crate) fn new(seed: u64) -> Self {
        // Mixed, so that close seeds start from states far apart.
        let mut random = Self { state: mix(seed) };
        random.next_u32();
        random
    }

    /// The next number, of 32 random bits.
    pub(crate) fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(PCG_MULTIPLIER).wrapping_add(PCG_INCREMENT);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "PCG32 keeps the low 32 bits of the xorshifted state"
        )]
        let xorshifted = (((old >> PCG_XORSHIFT) ^ old) >> PCG_OUTPUT_SHIFT) as u32;
        // The top 5 bits of the state.
        let rotation = (old >> PCG_ROTATION_SHIFT) as u32;
        xorshifted.rotate_right(rotation)
    }

    /// A number from `0.0` included to `1.0` excluded.
    pub(crate) fn unit(&mut self) -> f32 {
        #[expect(
            clippy::cast_precision_loss,
            reason = "24 bits fit exactly in the mantissa of an f32"
        )]
        let value = (self.next_u32() >> (u32::BITS - UNIT_BITS)) as f32;
        value * UNIT_STEP
    }

    /// A number between `low` and `high`.
    pub(crate) fn between(&mut self, low: f32, high: f32) -> f32 {
        low + self.unit() * (high - low)
    }

    /// A vector whose coordinates are each between `-1.0` and `1.0`.
    pub(crate) fn signed_vec3(&mut self) -> Vec3 {
        Vec3::new(
            self.between(-1.0, 1.0),
            self.between(-1.0, 1.0),
            self.between(-1.0, 1.0),
        )
    }

    /// A point inside the ball of radius `1.0` around the origin, every point as likely as any
    /// other.
    pub(crate) fn in_ball(&mut self) -> Vec3 {
        // A direction even over the sphere, from its height and its angle around `z`, then a
        // distance whose cube is even, since the volume grows with the cube of the radius.
        let z = self.between(-1.0, 1.0);
        let (sin, cos) = self.between(0.0, TAU).sin_cos();
        let across = (1.0 - z * z).max(0.0).sqrt();
        let distance = self.unit().cbrt();
        Vec3::new(across * cos, across * sin, z) * distance
    }
}

/// The mixing function of `SplitMix64`: every bit of the result depends on every bit of `value`.
fn mix(value: u64) -> u64 {
    let mut value = value.wrapping_add(SEED_INCREMENT);
    value = (value ^ (value >> MIX_SHIFTS[0])).wrapping_mul(MIX_MULTIPLIERS[0]);
    value = (value ^ (value >> MIX_SHIFTS[1])).wrapping_mul(MIX_MULTIPLIERS[1]);
    value ^ (value >> MIX_SHIFTS[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_stay_within_zero_and_one_and_spread_over_it() {
        let mut random = Random::new(3);
        let mut sum = 0.0;
        for _ in 0..10_000 {
            let unit = random.unit();
            assert!((0.0..1.0).contains(&unit), "{unit}");
            sum += unit;
        }
        let mean = sum / 10_000.0;
        assert!((mean - 0.5).abs() < 0.02, "{mean}");
    }

    #[test]
    fn the_same_seed_draws_the_same_numbers_and_unique_ones_differ() {
        let mut first = Random::new(42);
        let mut second = Random::new(42);
        for _ in 0..100 {
            assert_eq!(first.next_u32(), second.next_u32());
        }
        let mut first = Random::unique();
        let mut second = Random::unique();
        let first: Vec<u32> = (0..8).map(|_| first.next_u32()).collect();
        let second: Vec<u32> = (0..8).map(|_| second.next_u32()).collect();
        assert_ne!(first, second);
    }

    #[test]
    fn points_of_the_ball_stay_inside_it() {
        let mut random = Random::new(7);
        let mut farthest: f32 = 0.0;
        for _ in 0..10_000 {
            let point = random.in_ball();
            assert!(point.length() <= 1.0 + 1e-6, "{point}");
            farthest = farthest.max(point.length());
        }
        assert!(farthest > 0.95, "{farthest}");
    }
}
