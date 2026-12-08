//! `JobSystem::parallel_for`, `JobSystem::parallel_for_mut` and `JobSystem::parallel_for_split`.

use std::sync::atomic::{AtomicUsize, Ordering};

use fresnel_jobs::Splittable;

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

/// Two slices of the same length, cut together.
struct Pairs<'a> {
    written: &'a mut [usize],
    read: &'a [usize],
}

impl Splittable for Pairs<'_> {
    fn item_count(&self) -> usize {
        self.written.len()
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        let (written_left, written_right) = self.written.split_at_mut(mid);
        let (read_left, read_right) = self.read.split_at(mid);
        (
            Pairs {
                written: written_left,
                read: read_left,
            },
            Pairs {
                written: written_right,
                read: read_right,
            },
        )
    }
}

#[test]
fn split_loop_keeps_the_slices_aligned() {
    for_each_pool(|jobs| {
        for len in lengths() {
            for batch_len in BATCH_LENGTHS {
                let read: Vec<usize> = (0..len).collect();
                let mut written = vec![usize::MAX; len];
                let pairs = Pairs {
                    written: &mut written,
                    read: &read,
                };
                jobs.parallel_for_split(pairs, batch_len, |first_index, batch| {
                    for (offset, (item, &index)) in
                        batch.written.iter_mut().zip(batch.read).enumerate()
                    {
                        assert_eq!(*item, usize::MAX, "an item is visited twice");
                        assert_eq!(
                            index,
                            first_index + offset,
                            "the slices are cut at the same place"
                        );
                        *item = index;
                    }
                });
                assert_eq!(
                    written, read,
                    "len {len}, batch {batch_len}: every item is visited"
                );
            }
        }
    });
}
