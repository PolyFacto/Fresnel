//! Process-wide monotonic clock, shared by logging (rate limiting) and profiling.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Nanoseconds elapsed on a monotonic clock since its first use in the process.
pub(crate) fn monotonic_nanos() -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    saturating_nanos(ORIGIN.get_or_init(Instant::now).elapsed())
}

/// `duration` in nanoseconds, saturating at `u64::MAX` (about 584 years).
pub(crate) fn saturating_nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotonic_clock_never_goes_backwards() {
        let first = monotonic_nanos();
        assert!(monotonic_nanos() >= first);
    }

    #[test]
    fn durations_beyond_u64_saturate() {
        assert_eq!(saturating_nanos(Duration::MAX), u64::MAX);
        assert_eq!(saturating_nanos(Duration::from_micros(3)), 3_000);
    }
}
