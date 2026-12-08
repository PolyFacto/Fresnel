//! Rate limiting of repeated log messages, used by [`log_every!`](crate::log_every).

use std::fmt;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Sentinel stored in [`RateLimiter::last_emit_nanos`] before the first emission.
const NEVER_EMITTED: u64 = u64::MAX;

/// Lets one message through per interval at a call site, and counts the ones it holds back.
///
/// Lock-free: concurrent callers race on one atomic; exactly one of them emits per interval.
#[derive(Debug)]
pub struct RateLimiter {
    /// Monotonic time of the last emission, in nanoseconds since [`monotonic_nanos`]'s origin.
    last_emit_nanos: AtomicU64,
    /// Messages held back since the last emission.
    suppressed: AtomicU64,
}

impl RateLimiter {
    /// Creates a limiter that lets its first message through.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            last_emit_nanos: AtomicU64::new(NEVER_EMITTED),
            suppressed: AtomicU64::new(0),
        }
    }

    /// Whether a message may be emitted now, at most once per `interval`.
    ///
    /// Returns the number of messages held back since the previous emission, or `None` if this one must be
    /// held back.
    pub fn check(&self, interval: Duration) -> Option<u64> {
        self.check_at(monotonic_nanos(), saturating_nanos(interval))
    }

    fn check_at(&self, now_nanos: u64, interval_nanos: u64) -> Option<u64> {
        let last = self.last_emit_nanos.load(Ordering::Relaxed);
        let is_within_interval =
            last != NEVER_EMITTED && now_nanos.saturating_sub(last) < interval_nanos;
        if is_within_interval
            || self
                .last_emit_nanos
                .compare_exchange(last, now_nanos, Ordering::Relaxed, Ordering::Relaxed)
                .is_err()
        {
            self.suppressed.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        Some(self.suppressed.swap(0, Ordering::Relaxed))
    }
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

/// Suffix appended to a rate-limited message: empty when nothing was held back.
#[derive(Clone, Copy, Debug)]
pub struct SuppressedSuffix(pub u64);

impl fmt::Display for SuppressedSuffix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            0 => Ok(()),
            1 => f.write_str(" (1 similar message suppressed)"),
            count => write!(f, " ({count} similar messages suppressed)"),
        }
    }
}

/// Nanoseconds elapsed on a monotonic clock since its first use in the process.
fn monotonic_nanos() -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    saturating_nanos(ORIGIN.get_or_init(Instant::now).elapsed())
}

fn saturating_nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERVAL_NANOS: u64 = 1_000;

    #[test]
    fn first_message_is_emitted() {
        assert_eq!(RateLimiter::new().check_at(0, INTERVAL_NANOS), Some(0));
    }

    #[test]
    fn messages_within_the_interval_are_held_back() {
        let limiter = RateLimiter::new();
        limiter.check_at(0, INTERVAL_NANOS);
        assert_eq!(limiter.check_at(1, INTERVAL_NANOS), None);
        assert_eq!(limiter.check_at(INTERVAL_NANOS - 1, INTERVAL_NANOS), None);
    }

    #[test]
    fn message_after_the_interval_reports_the_held_back_count() {
        let limiter = RateLimiter::new();
        limiter.check_at(0, INTERVAL_NANOS);
        limiter.check_at(1, INTERVAL_NANOS);
        limiter.check_at(2, INTERVAL_NANOS);
        assert_eq!(limiter.check_at(INTERVAL_NANOS, INTERVAL_NANOS), Some(2));
    }

    #[test]
    fn held_back_count_restarts_after_each_emission() {
        let limiter = RateLimiter::new();
        limiter.check_at(0, INTERVAL_NANOS);
        limiter.check_at(1, INTERVAL_NANOS);
        limiter.check_at(INTERVAL_NANOS, INTERVAL_NANOS);
        assert_eq!(
            limiter.check_at(2 * INTERVAL_NANOS, INTERVAL_NANOS),
            Some(0)
        );
    }

    #[test]
    fn suffix_is_empty_when_nothing_was_held_back() {
        assert_eq!(SuppressedSuffix(0).to_string(), "");
        assert_eq!(
            SuppressedSuffix(1).to_string(),
            " (1 similar message suppressed)"
        );
        assert_eq!(
            SuppressedSuffix(3).to_string(),
            " (3 similar messages suppressed)"
        );
    }
}
