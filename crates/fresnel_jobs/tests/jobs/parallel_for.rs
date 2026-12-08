//! `JobSystem::parallel_for` and `JobSystem::parallel_for_mut`.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::common::{for_each_pool, panic_message, scaled};

/// Slice lengths covering the empty slice, a single batch, uneven last batches and many batches.
fn lengths() -> [usize; 5] {
    [0, 1, 7, 100, scaled(5_000, 300)]
}

/// Batch lengths covering 0 (treated as 1), uneven splits and a batch larger than the slice.
const BATCH_LENGTHS: [usize; 5] = [0, 1, 3, 64, 10_000];

#[test]
fn every_item_is_visited_once_with_its_index() {
    for_each_pool(|jobs| {
        for len in lengths() {
            for batch_len in BATCH_LENGTHS {
                let mut items = vec![usize::MAX; len];
                jobs.parallel_for_mut(&mut items, batch_len, |first_index, batch| {
                    for (offset, item) in batch.iter_mut().enumerate() {
                        assert_eq!(*item, usize::MAX, "an item is visited twice");
                        *item = first_index + offset;
                    }
                });
                assert!(
                    items.iter().enumerate().all(|(index, &item)| item == index),
                    "len {len}, batch {batch_len}: every item gets its own index"
                );
            }
        }
    });
}

#[test]
fn batches_have_the_requested_length() {
    for_each_pool(|jobs| {
        let items = vec![0_u8; 103];
        let batches = std::sync::Mutex::new(Vec::new());
        jobs.parallel_for(&items, 10, |first_index, batch| {
            batches
                .lock()
                .expect("no test thread panics while holding the lock")
                .push((first_index, batch.len()));
        });
        let mut batches = batches.into_inner().expect("the lock is not poisoned");
        batches.sort_unstable();
        let expected: Vec<_> = (0..11)
            .map(|batch| (batch * 10, if batch == 10 { 3 } else { 10 }))
            .collect();
        assert_eq!(batches, expected);
    });
}

#[test]
fn read_only_loop_sees_every_item() {
    let len = scaled(10_000, 200);
    for_each_pool(|jobs| {
        let items: Vec<usize> = (0..len).collect();
        let sum = AtomicUsize::new(0);
        jobs.parallel_for(&items, 16, |_, batch| {
            sum.fetch_add(batch.iter().sum(), Ordering::Relaxed);
        });
        assert_eq!(sum.into_inner(), len * (len - 1) / 2);
    });
}

#[test]
fn panic_in_a_batch_is_resumed() {
    for_each_pool(|jobs| {
        let items = vec![0_u32; 64];
        let message = panic_message(|| {
            jobs.parallel_for(&items, 4, |first_index, _| {
                assert_ne!(first_index, 32, "batch 32 failed");
            });
        });
        assert!(
            message.contains("batch 32 failed"),
            "unexpected message: {message}"
        );
    });
}
