//! The fixed tick: the rate at which the simulation of a game advances.

use std::time::Duration;

/// The number of fixed ticks per second.
///
/// The simulation advances one tick at a time, by running the tick schedule (see
/// [`Schedule`](crate::Schedule)): the gameplay, the physics and the networking rely on a fixed
/// step. The frame schedule, for the presentation, runs once per frame instead, whatever the rate
/// of the screen.
pub const TICK_RATE_HZ: u32 = 60;

/// The time one fixed tick simulates: `1 / TICK_RATE_HZ` seconds.
pub const TICK_DURATION: Duration = match Duration::from_secs(1).checked_div(TICK_RATE_HZ) {
    Some(duration) => duration,
    None => panic!("the tick rate is not zero"),
};
