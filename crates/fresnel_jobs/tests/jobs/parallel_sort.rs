//! `JobSystem::parallel_sort`.

use std::cmp::Ordering;

use crate::common::{for_each_pool, panic_message, scaled};

/// Slice lengths covering the empty slice, a single batch, uneven last batches and many merge passes.
fn lengths() -> [usize; 6] {
    [0, 1, 2, 7, 100, scaled(5_000, 300)]
}

/// Batch lengths covering 0 (treated as 1), uneven splits and a batch larger than the slice.
const BATCH_LENGTHS: [usize; 5] = [0, 1, 3, 64, 10_000];

/// A prime step, to scatter values in no particular order.
const SCATTER_STEP: usize = 7_919;

/// `len` values in no particular order, a few of them repeated (keys collide).
fn scattered(len: usize) -> Vec<(usize, u8)> {
    (0..len)
        .map(|index| ((index * SCATTER_STEP) % len.max(1) / 2, (index % 3) as u8))
        .collect()
}

#[test]
fn items_come_out_sorted_and_whole() {
    for_each_pool(|jobs| {
        let mut scratch = Vec::new();
        for len in lengths() {
            for batch_len in BATCH_LENGTHS {
                let mut items = scattered(len);
                let mut expected = items.clone();
                expected.sort_unstable();
                jobs.parallel_sort(&mut items, batch_len, &mut scratch);
                assert_eq!(items, expected, "len {len}, batch {batch_len}");
            }
        }
    });
}

#[test]
fn sorted_items_stay_sorted() {
    for_each_pool(|jobs| {
        let sorted: Vec<usize> = (0..scaled(1_000, 100)).collect();
        let mut items = sorted.clone();
        jobs.parallel_sort(&mut items, 16, &mut Vec::new());
        assert_eq!(items, sorted);
    });
}

#[test]
fn scratch_keeps_its_memory() {
    for_each_pool(|jobs| {
        let mut scratch = Vec::new();
        let mut items = scattered(scaled(1_000, 100));
        jobs.parallel_sort(&mut items, 16, &mut scratch);
        let capacity = scratch.capacity();
        let mut items = scattered(scaled(1_000, 100));
        jobs.parallel_sort(&mut items, 16, &mut scratch);
        assert_eq!(scratch.capacity(), capacity);
    });
}

#[test]
fn a_panicking_comparison_is_resumed_by_the_caller() {
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Fussy(u32);
    impl Ord for Fussy {
        fn cmp(&self, _: &Self) -> Ordering {
            panic!("cannot compare");
        }
    }
    impl PartialOrd for Fussy {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }
    for_each_pool(|jobs| {
        let message = panic_message(|| {
            let mut items = [Fussy(2), Fussy(1), Fussy(3), Fussy(0)];
            jobs.parallel_sort(&mut items, 1, &mut Vec::new());
        });
        assert_eq!(message, "cannot compare");
    });
}
