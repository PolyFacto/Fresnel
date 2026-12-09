//! Bursts of file changes: an export writing many files is gathered into one reload.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Time without a new change after which a burst is over: long enough for an export to write its next file,
/// short enough for a reload to feel immediate.
pub(crate) const QUIET_PERIOD: Duration = Duration::from_millis(200);

/// The entries on disk changed since the last burst ended, and when the latest change was seen.
#[derive(Debug, Default)]
pub(crate) struct Burst {
    touched: BTreeSet<PathBuf>,
    /// `None` while no change is waiting.
    last_change: Option<Instant>,
}

impl Burst {
    /// Adds a change seen at `now`, which touched the entries on disk `touched`: none if the system could not
    /// say which.
    pub(crate) fn record(&mut self, touched: impl IntoIterator<Item = PathBuf>, now: Instant) {
        self.touched.extend(touched);
        self.last_change = Some(now);
    }

    /// Puts back `touched`, entries of a burst that could not be handled: they join the next burst, which only
    /// a new change starts.
    pub(crate) fn keep(&mut self, touched: Vec<PathBuf>) {
        self.touched.extend(touched);
    }

    /// The entries the burst touched, each once, if it is over at `now`: changes were seen, and none for the
    /// [`QUIET_PERIOD`]. A new burst starts.
    pub(crate) fn take_if_over(&mut self, now: Instant) -> Option<Vec<PathBuf>> {
        let last_change = self.last_change?;
        if now.saturating_duration_since(last_change) < QUIET_PERIOD {
            return None;
        }
        self.last_change = None;
        Some(std::mem::take(&mut self.touched).into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_happens_without_changes() {
        assert_eq!(Burst::default().take_if_over(Instant::now()), None);
    }

    #[test]
    fn a_burst_is_over_after_a_quiet_period() {
        let start = Instant::now();
        let mut burst = Burst::default();
        burst.record([PathBuf::from("a.png")], start);
        assert_eq!(burst.take_if_over(start), None);
        assert_eq!(burst.take_if_over(start + QUIET_PERIOD / 2), None);
        assert_eq!(
            burst.take_if_over(start + QUIET_PERIOD),
            Some(vec![PathBuf::from("a.png")])
        );
        assert_eq!(burst.take_if_over(start + QUIET_PERIOD * 2), None, "taken");
    }

    #[test]
    fn each_change_extends_the_burst_and_each_entry_counts_once() {
        let start = Instant::now();
        let mut burst = Burst::default();
        let step = QUIET_PERIOD / 2;
        for (position, name) in ["b.png", "a.png", "b.png"].into_iter().enumerate() {
            let at = start + step * position as u32;
            assert_eq!(burst.take_if_over(at), None);
            burst.record([PathBuf::from(name)], at);
        }
        let last = start + step * 2;
        assert_eq!(burst.take_if_over(last + step), None);
        assert_eq!(
            burst.take_if_over(last + QUIET_PERIOD),
            Some(vec![PathBuf::from("a.png"), PathBuf::from("b.png")])
        );
    }

    #[test]
    fn a_change_the_system_cannot_place_still_ends_in_a_burst() {
        let start = Instant::now();
        let mut burst = Burst::default();
        burst.record([], start);
        assert_eq!(burst.take_if_over(start + QUIET_PERIOD), Some(Vec::new()));
    }

    #[test]
    fn kept_entries_wait_for_the_next_change() {
        let start = Instant::now();
        let mut burst = Burst::default();
        burst.keep(vec![PathBuf::from("a.png")]);
        assert_eq!(burst.take_if_over(start + QUIET_PERIOD), None);
        burst.record([PathBuf::from("b.png")], start);
        assert_eq!(
            burst.take_if_over(start + QUIET_PERIOD),
            Some(vec![PathBuf::from("a.png"), PathBuf::from("b.png")])
        );
    }
}
