//! Sorting a slice in parallel: batches sorted at the same time, then merged two by two.

use crate::job_system::JobSystem;

impl JobSystem {
    /// Sorts `items`, in parallel: batches of `batch_len` items are sorted at the same time, then the sorted
    /// runs are merged two by two, each pass merging all its pairs at the same time. A `batch_len` of 0 counts
    /// as 1.
    ///
    /// `scratch` holds the items between passes. It is resized to the length of `items` and keeps its memory:
    /// sorting the same number of items again allocates nothing.
    ///
    /// Like `sort_unstable`, the order of equal items is unspecified; it never depends on the threads, only on
    /// the items and `batch_len`. Choose `batch_len` as for [`JobSystem::parallel_for`]: sorting a batch should
    /// take a few microseconds or more.
    ///
    /// # Panics
    ///
    /// If `Ord` panics, the panic is resumed here once every batch has finished or stopped.
    ///
    /// ```
    /// let jobs = fresnel_jobs::JobSystem::new()?;
    /// let mut depths: Vec<u32> = (0..10_000).map(|index| index * 7_919 % 10_000).collect();
    /// let mut scratch = Vec::new();
    /// jobs.parallel_sort(&mut depths, 1_000, &mut scratch);
    /// assert!(depths.windows(2).all(|pair| pair[0] <= pair[1]));
    /// # Ok::<(), fresnel_jobs::Error>(())
    /// ```
    pub fn parallel_sort<T>(&self, items: &mut [T], batch_len: usize, scratch: &mut Vec<T>)
    where
        T: Ord + Copy + Send + Sync,
    {
        let batch_len = batch_len.max(1);
        self.parallel_for_mut(items, batch_len, |_, batch| batch.sort_unstable());
        let Some(&filler) = items.first() else {
            return;
        };
        scratch.clear();
        scratch.resize(items.len(), filler);
        let mut run_len = batch_len;
        // Where the sorted runs are: `items` after the batches, then each pass moves them to the other side.
        let mut runs_in_items = true;
        while run_len < items.len() {
            let (runs, merged) = if runs_in_items {
                (&*items, scratch.as_mut_slice())
            } else {
                (scratch.as_slice(), &mut *items)
            };
            // Batches of two runs start at multiples of their length, where the runs start.
            self.parallel_for_mut(merged, 2 * run_len, |first_index, merged| {
                let pair = &runs[first_index..first_index + merged.len()];
                merge(pair, run_len, merged);
            });
            runs_in_items = !runs_in_items;
            run_len *= 2;
        }
        if !runs_in_items {
            items.copy_from_slice(scratch);
        }
    }
}

/// Merges the two sorted runs of `pair` (the first `first_len` items, then the rest) into `merged`, of the same
/// length.
fn merge<T: Ord + Copy>(pair: &[T], first_len: usize, merged: &mut [T]) {
    let (mut first, mut second) = pair.split_at(first_len.min(pair.len()));
    for slot in merged {
        // Equal items come from the first run first.
        let from_first = match (first.first(), second.first()) {
            (Some(left), Some(right)) => left <= right,
            (left, _) => left.is_some(),
        };
        let source = if from_first { &mut first } else { &mut second };
        let (item, rest) = source
            .split_first()
            .expect("the runs hold as many items as `merged`");
        *slot = *item;
        *source = rest;
    }
}
