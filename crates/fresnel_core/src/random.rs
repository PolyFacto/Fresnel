//! Seeded random numbers: the same seed always gives the same sequence, on every machine and every run.
//!
//! Simulation code never uses global or OS randomness (`docs/process/coding-conventions.md`): it draws from an
//! [`Rng`] built from a seed, so that a replay or a test reproduces the same game.

use std::ops::Range;

/// Increment of the SplitMix64 sequence (2^64 divided by the golden ratio).
const SPLITMIX_INCREMENT: u64 = 0x9E37_79B9_7F4A_7C15;
/// First multiplier of the SplitMix64 output function (S. Vigna).
const SPLITMIX_MULTIPLIER_1: u64 = 0xBF58_476D_1CE4_E5B9;
/// Second multiplier of the SplitMix64 output function (S. Vigna).
const SPLITMIX_MULTIPLIER_2: u64 = 0x94D0_49BB_1331_11EB;
/// Right shifts of the SplitMix64 output function, in order.
const SPLITMIX_SHIFTS: [u32; 3] = [30, 27, 31];
/// Rotation of the xoshiro256++ output: `rotl(s0 + s3, 23) + s0`.
const XOSHIRO_OUTPUT_ROTATION: u32 = 23;
/// Left shift of the xoshiro256++ state update.
const XOSHIRO_STATE_SHIFT: u32 = 17;
/// Rotation of the xoshiro256++ state update.
const XOSHIRO_STATE_ROTATION: u32 = 45;
/// Mixed into the stream number so that stream 0 of seed `s` does not start from the same state as a plain
/// SplitMix64 sequence seeded with `s`.
const STREAM_SALT: u64 = 0x6A09_E667_F3BC_C908;
/// Bits of a `u64` beyond those of a `u32`.
const HIGH_HALF_SHIFT: u32 = u64::BITS - u32::BITS;
/// Bits of a `u64` beyond the precision of an `f32` (24 significant bits).
const F32_DISCARDED_BITS: u32 = u64::BITS - f32::MANTISSA_DIGITS;
/// The gap between two consecutive values of [`Rng::next_f32`]: 2^-24.
const F32_UNIT: f32 = 1.0 / (1_u32 << f32::MANTISSA_DIGITS) as f32;

/// A seeded generator of random numbers (xoshiro256++, by D. Blackman and S. Vigna): fast, 32 bytes of state,
/// statistically sound for games, not for cryptography.
///
/// A generator is built from a **seed** and a **stream** number. The same pair always gives the same sequence;
/// two streams of one seed give sequences that look unrelated, so that each use (combat, loot, AI) draws from
/// its own stream and drawing more in one never shifts the others.
///
/// ```
/// use fresnel_core::Rng;
///
/// /// Stream of the loot drops.
/// const LOOT_STREAM: u64 = 1;
///
/// let mut loot = Rng::new(42, LOOT_STREAM);
/// let mut replay = Rng::new(42, LOOT_STREAM);
/// let roll = loot.below(6) + 1;
/// assert!((1..=6).contains(&roll));
/// assert_eq!(replay.below(6) + 1, roll);
/// ```
///
/// `Rng` is `Clone` but not `Copy`: a copy made by accident would repeat the numbers of the original.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    state: [u64; 4],
}

impl Rng {
    /// A generator for stream `stream` of `seed`.
    #[must_use]
    pub fn new(seed: u64, stream: u64) -> Self {
        // Both mixes are bijections: two seeds of one stream, or two streams of one seed, never share a start.
        let mut splitmix = SplitMix64(seed ^ splitmix_output(stream ^ STREAM_SALT));
        Self {
            // SplitMix64 outputs are a bijection of distinct inputs: at most one of the four is zero, so the
            // state is never all zeros (the one state xoshiro cannot leave).
            state: [(); 4].map(|()| splitmix.next_u64()),
        }
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let [s0, s1, s2, s3] = &mut self.state;
        let result = s0
            .wrapping_add(*s3)
            .rotate_left(XOSHIRO_OUTPUT_ROTATION)
            .wrapping_add(*s0);
        let shifted = *s1 << XOSHIRO_STATE_SHIFT;
        *s2 ^= *s0;
        *s3 ^= *s1;
        *s1 ^= *s2;
        *s0 ^= *s3;
        *s2 ^= shifted;
        *s3 = s3.rotate_left(XOSHIRO_STATE_ROTATION);
        result
    }

    /// The next 32 random bits.
    pub fn next_u32(&mut self) -> u32 {
        // The high bits of xoshiro256++ are its strongest.
        (self.next_u64() >> HIGH_HALF_SHIFT) as u32
    }

    /// A number in `[0, 1)`, every multiple of 2^-24 in that range being equally likely.
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> F32_DISCARDED_BITS) as f32 * F32_UNIT
    }

    /// A number in `0..bound`, every value being equally likely (no modulo bias, D. Lemire's method).
    ///
    /// # Panics
    ///
    /// If `bound` is 0: the range is empty.
    pub fn below(&mut self, bound: u32) -> u32 {
        assert!(bound > 0, "`Rng::below` needs a bound above 0");
        let mut product = u64::from(self.next_u32()) * u64::from(bound);
        // The low half is below `bound` in at most `bound` cases out of 2^32: only then can the result be
        // biased, and the draw is retried if it falls in the excess.
        if (product as u32) < bound {
            let threshold = bound.wrapping_neg() % bound;
            while (product as u32) < threshold {
                product = u64::from(self.next_u32()) * u64::from(bound);
            }
        }
        (product >> u32::BITS) as u32
    }

    /// A number in `range` (start included, end excluded).
    ///
    /// # Panics
    ///
    /// If the range is empty (`range.start >= range.end`) or not finite.
    pub fn range_f32(&mut self, range: Range<f32>) -> f32 {
        assert!(
            range.start < range.end && (range.end - range.start).is_finite(),
            "`Rng::range_f32` needs a finite, non-empty range, got {range:?}"
        );
        let value = range.start + (range.end - range.start) * self.next_f32();
        // Rounding can land on the end for a large start; the end is excluded.
        value.min(range.end.next_down())
    }
}

/// The SplitMix64 sequence (S. Vigna), used to spread a seed over the generator's state.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(SPLITMIX_INCREMENT);
        splitmix_output(self.0)
    }
}

/// The SplitMix64 output function: a bijection of `u64` that mixes every input bit into every output bit.
fn splitmix_output(value: u64) -> u64 {
    let [first, second, last] = SPLITMIX_SHIFTS;
    let value = (value ^ (value >> first)).wrapping_mul(SPLITMIX_MULTIPLIER_1);
    let value = (value ^ (value >> second)).wrapping_mul(SPLITMIX_MULTIPLIER_2);
    value ^ (value >> last)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws of the statistical checks.
    const DRAW_COUNT: u32 = 60_000;
    /// Buckets of the uniformity checks.
    const BUCKET_COUNT: u32 = 6;
    /// Largest relative deviation of a bucket from its expected count: about six standard deviations.
    const BUCKET_TOLERANCE: f64 = 0.06;

    /// Counts of `draw()` (in `0..BUCKET_COUNT`) over [`DRAW_COUNT`] draws, checked to be about equal.
    fn assert_uniform(mut draw: impl FnMut() -> u32) {
        let mut counts = [0_u32; BUCKET_COUNT as usize];
        for _ in 0..DRAW_COUNT {
            counts[draw() as usize] += 1;
        }
        let expected = f64::from(DRAW_COUNT / BUCKET_COUNT);
        for count in counts {
            let deviation = (f64::from(count) - expected).abs() / expected;
            assert!(deviation < BUCKET_TOLERANCE, "counts {counts:?}");
        }
    }

    #[test]
    fn splitmix_matches_the_reference_sequence() {
        let mut splitmix = SplitMix64(0);
        let firsts = [(); 3].map(|()| splitmix.next_u64());
        assert_eq!(
            firsts,
            [
                0xE220_A839_7B1D_CDAF,
                0x6E78_9E6A_A1B9_65F4,
                0x06C4_5D18_8009_454F
            ]
        );
    }

    #[test]
    fn xoshiro_matches_the_reference_sequence() {
        let mut rng = Rng {
            state: [1, 2, 3, 4],
        };
        let firsts = [(); 3].map(|()| rng.next_u64());
        assert_eq!(firsts, [41_943_041, 58_720_359, 3_588_806_011_781_223]);
    }

    #[test]
    fn same_seed_and_stream_give_the_same_sequence() {
        let mut first = Rng::new(7, 3);
        let mut second = Rng::new(7, 3);
        for _ in 0..DRAW_COUNT {
            assert_eq!(first.next_u64(), second.next_u64());
        }
    }

    #[test]
    fn neighbouring_seeds_and_streams_give_different_sequences() {
        let start = |seed, stream| Rng::new(seed, stream).next_u64();
        assert_ne!(start(7, 3), start(8, 3));
        assert_ne!(start(7, 3), start(7, 4));
        assert_ne!(start(0, 1), start(1, 0));
    }

    #[test]
    fn below_is_uniform_and_in_range() {
        let mut rng = Rng::new(1, 0);
        assert_uniform(|| rng.below(BUCKET_COUNT));
    }

    #[test]
    fn below_one_is_always_zero() {
        let mut rng = Rng::new(1, 0);
        assert!((0..DRAW_COUNT).all(|_| rng.below(1) == 0));
    }

    #[test]
    #[should_panic(expected = "bound above 0")]
    fn below_zero_panics() {
        Rng::new(1, 0).below(0);
    }

    #[test]
    fn next_f32_is_uniform_in_the_unit_interval() {
        let mut rng = Rng::new(2, 0);
        assert_uniform(|| {
            let value = rng.next_f32();
            assert!((0.0..1.0).contains(&value));
            (value * BUCKET_COUNT as f32) as u32
        });
    }

    #[test]
    fn range_f32_stays_in_range() {
        let mut rng = Rng::new(3, 0);
        let range = -2.5..4.0;
        assert!((0..DRAW_COUNT).all(|_| range.contains(&rng.range_f32(range.clone()))));
    }

    #[test]
    fn range_f32_excludes_the_end_even_after_rounding() {
        // At 2^24, consecutive f32 values are 2 apart: start + span * u rounds to the end for u close to 1.
        let start = (1_u32 << f32::MANTISSA_DIGITS) as f32;
        let end = start.next_up();
        let mut rng = Rng::new(4, 0);
        assert!((0..DRAW_COUNT).all(|_| rng.range_f32(start..end) == start));
    }

    #[test]
    #[should_panic(expected = "non-empty range")]
    fn empty_range_panics() {
        Rng::new(1, 0).range_f32(1.0..1.0);
    }
}
