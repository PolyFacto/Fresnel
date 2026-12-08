//! Named random number streams of the simulation, as resources.

use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};

use fresnel_core::Rng;
use fresnel_ecs::Resource;

/// FNV-1a offset basis (64 bits).
const FNV_OFFSET_BASIS: u64 = 0xCBF2_9CE4_8422_2325;
/// FNV-1a prime (64 bits).
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

/// Names a random number stream of the simulation: a marker type, one per use of randomness.
///
/// ```
/// use fresnel_app::RngStreamName;
///
/// /// Randomness of the loot drops.
/// struct LootRng;
///
/// impl RngStreamName for LootRng {
///     const NAME: &'static str = "gameplay.loot";
/// }
/// ```
///
/// The name, not the type, chooses the stream: renaming the type keeps the numbers, renaming the stream
/// changes them.
pub trait RngStreamName: 'static {
    /// The stream's name, by convention `area.what`. Two streams of one app must have different names.
    const NAME: &'static str;
}

/// The random number stream `S` of the simulation, a resource; systems draw from it with
/// `ResMut<RngStream<S>>`, which dereferences to an [`Rng`].
///
/// Every stream starts from the app's seed and its own name ([`App::add_rng_stream`](crate::App::add_rng_stream)):
/// the same seed replays the same game, and drawing more numbers from one stream never shifts another. Each
/// stream is its own resource type, so systems drawing from different streams run in parallel, and systems
/// sharing one run in a fixed order: the numbers each one gets never depend on the threads.
pub struct RngStream<S> {
    rng: Rng,
    /// `fn() -> S`: the stream neither holds nor drops an `S`, and is `Send + Sync` whatever `S` is.
    name: PhantomData<fn() -> S>,
}

impl<S: RngStreamName> Resource for RngStream<S> {}

impl<S: RngStreamName> RngStream<S> {
    /// The stream `S` of `seed`.
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed, stream_number(S::NAME)),
            name: PhantomData,
        }
    }
}

impl<S> Deref for RngStream<S> {
    type Target = Rng;

    fn deref(&self) -> &Rng {
        &self.rng
    }
}

impl<S> DerefMut for RngStream<S> {
    fn deref_mut(&mut self) -> &mut Rng {
        &mut self.rng
    }
}

/// The stream number of the stream named `name`: its FNV-1a hash, stable across builds and machines.
const fn stream_number(name: &str) -> u64 {
    let bytes = name.as_bytes();
    let mut hash = FNV_OFFSET_BASIS;
    let mut index = 0;
    while index < bytes.len() {
        hash = (hash ^ bytes[index] as u64).wrapping_mul(FNV_PRIME);
        index += 1;
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Loot;
    impl RngStreamName for Loot {
        const NAME: &'static str = "gameplay.loot";
    }

    struct Combat;
    impl RngStreamName for Combat {
        const NAME: &'static str = "gameplay.combat";
    }

    #[test]
    fn stream_numbers_match_the_fnv_reference() {
        assert_eq!(stream_number(""), FNV_OFFSET_BASIS);
        assert_eq!(stream_number("a"), 0xAF63_DC4C_8601_EC8C);
    }

    #[test]
    fn a_stream_depends_on_its_seed_and_its_name() {
        let first_loot = |seed| RngStream::<Loot>::new(seed).next_u64();
        assert_eq!(first_loot(1), first_loot(1));
        assert_ne!(first_loot(1), first_loot(2));
        assert_ne!(first_loot(1), RngStream::<Combat>::new(1).next_u64());
    }
}
