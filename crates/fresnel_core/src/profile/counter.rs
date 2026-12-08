//! Named per-frame counters, behind [`profile_count!`](crate::profile_count) and
//! [`profile_set!`](crate::profile_set).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

/// Counters that have been used at least once, sorted by name so that equal names are adjacent.
static COUNTERS: Mutex<Vec<&'static Counter>> = Mutex::new(Vec::new());

/// The counter of one call site. Updating it is one relaxed atomic operation.
#[derive(Debug)]
pub struct Counter {
    name: &'static str,
    value: AtomicU64,
    is_registered: AtomicBool,
}

impl Counter {
    /// Creates an unregistered counter; it registers itself on first use.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            value: AtomicU64::new(0),
            is_registered: AtomicBool::new(false),
        }
    }

    /// Adds `amount` to this frame's value.
    #[inline]
    pub fn add(&'static self, amount: u64) {
        self.value.fetch_add(amount, Ordering::Relaxed);
        self.ensure_registered();
    }

    /// Replaces this frame's value.
    #[inline]
    pub fn set(&'static self, value: u64) {
        self.value.store(value, Ordering::Relaxed);
        self.ensure_registered();
    }

    #[inline]
    fn ensure_registered(&'static self) {
        if !self.is_registered.load(Ordering::Relaxed) {
            self.register();
        }
    }

    #[cold]
    fn register(&'static self) {
        let mut counters = COUNTERS.lock().unwrap_or_else(PoisonError::into_inner);
        // Checked again under the lock: two threads may both have seen the counter unregistered.
        if !self.is_registered.swap(true, Ordering::Relaxed) {
            let index = counters.partition_point(|counter| counter.name <= self.name);
            counters.insert(index, self);
        }
    }
}

/// Value of one named counter over a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CounterSample {
    name: &'static str,
    value: u64,
}

impl CounterSample {
    /// Name given to [`profile_count!`](crate::profile_count) or [`profile_set!`](crate::profile_set).
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Value over the frame, summed across the call sites sharing the name.
    #[must_use]
    pub const fn value(&self) -> u64 {
        self.value
    }
}

/// Replaces `samples` with the value of every registered counter, sorted by name, and restarts the counters
/// from zero.
pub(crate) fn drain_counters(samples: &mut Vec<CounterSample>) {
    samples.clear();
    let counters = COUNTERS.lock().unwrap_or_else(PoisonError::into_inner);
    for counter in counters.iter() {
        push_merged(
            samples,
            counter.name,
            counter.value.swap(0, Ordering::Relaxed),
        );
    }
}

/// Appends a sample to `samples`, sorted by name, adding it to the last one when the name is the same.
fn push_merged(samples: &mut Vec<CounterSample>, name: &'static str, value: u64) {
    match samples.last_mut() {
        Some(last) if last.name == name => last.value = last.value.saturating_add(value),
        _ => samples.push(CounterSample { name, value }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_with_the_same_name_are_summed() {
        let mut samples = Vec::new();
        push_merged(&mut samples, "a", 1);
        push_merged(&mut samples, "b", 2);
        push_merged(&mut samples, "b", 3);
        assert_eq!(
            samples,
            [
                CounterSample {
                    name: "a",
                    value: 1
                },
                CounterSample {
                    name: "b",
                    value: 5
                },
            ]
        );
    }

    #[test]
    fn merged_samples_saturate_instead_of_overflowing() {
        let mut samples = Vec::new();
        push_merged(&mut samples, "a", u64::MAX);
        push_merged(&mut samples, "a", 1);
        assert_eq!(samples[0].value(), u64::MAX);
    }
}
