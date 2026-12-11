//! Lock-free queue between exactly two threads, one pushing and one popping: the game's commands to the audio
//! thread, and the frames of streamed music from their decoder to the voice playing them.
//!
//! A fixed ring of slots, allocated once: pushing and popping never allocate, never lock and never wait, so the
//! audio thread can use it ([ADR 0062](../../../docs/decisions/0062-audio-output-mixer-and-voices.md)). Each side
//! owns its index and only reads the other's when its cached copy says the ring is full (or empty).

use std::mem::MaybeUninit;

use crate::sync::{Arc, AtomicUsize, Ordering, UnsafeCell};

/// The two ends of a new queue holding at most `capacity` values, rounded up to a power of two.
///
/// # Panics
///
/// If `capacity` is zero.
pub(crate) fn queue<T>(capacity: usize) -> (Producer<T>, Consumer<T>) {
    assert!(capacity > 0, "a queue holds at least one value");
    let capacity = capacity.next_power_of_two();
    let ring = Arc::new(Ring {
        slots: (0..capacity)
            .map(|_| UnsafeCell::new(MaybeUninit::uninit()))
            .collect(),
        mask: capacity - 1,
        head: AtomicUsize::new(0),
        tail: AtomicUsize::new(0),
    });
    (
        Producer {
            ring: Arc::clone(&ring),
            tail: 0,
            cached_head: 0,
        },
        Consumer {
            ring,
            head: 0,
            cached_tail: 0,
        },
    )
}

/// The slots shared by the two ends.
///
/// Indices count every value ever pushed (or popped) and wrap around `usize`; a value's slot is its index masked
/// by the capacity. The slots from `head` (included) to `tail` (excluded) hold values: only the consumer reads
/// them, then moves `head` past them; the others are free: only the producer writes them, then moves `tail`.
struct Ring<T> {
    slots: Box<[UnsafeCell<MaybeUninit<T>>]>,
    /// The capacity minus one: a power of two minus one.
    mask: usize,
    /// The index of the next value to pop: written by the consumer only.
    head: AtomicUsize,
    /// The index of the next value to push: written by the producer only.
    tail: AtomicUsize,
}

// SAFETY: a value is written by the producer's thread, then read (moved out) by the consumer's: `T: Send` is
// what that needs. Each slot is reached by one side at a time, ordered by the `Release` store of the index
// that hands it over and the `Acquire` load that takes it.
unsafe impl<T: Send> Send for Ring<T> {}
// SAFETY: as for `Send`: the ring is shared by the two ends, each reaching only the slots it owns.
unsafe impl<T: Send> Sync for Ring<T> {}

impl<T> Ring<T> {
    fn capacity(&self) -> usize {
        self.mask + 1
    }
}

impl<T> Drop for Ring<T> {
    fn drop(&mut self) {
        // Both ends are gone: the values still queued are dropped here, once.
        let tail = self.tail.load(Ordering::Acquire);
        let mut head = self.head.load(Ordering::Acquire);
        while head != tail {
            self.slots[head & self.mask].with_mut(|slot| {
                // SAFETY: the slots from `head` to `tail` hold values that were pushed and never popped, and
                // nothing else can reach them any more.
                unsafe { (*slot).assume_init_drop() };
            });
            head = head.wrapping_add(1);
        }
    }
}

/// The end that pushes values, owned by one thread.
pub(crate) struct Producer<T> {
    ring: Arc<Ring<T>>,
    /// The ring's `tail`, which only this end writes.
    tail: usize,
    /// The consumer's `head` as last read: values up to it are popped for sure.
    cached_head: usize,
}

impl<T> Producer<T> {
    /// Pushes `value`, or gives it back if the queue is full.
    ///
    /// # Errors
    ///
    /// `value` itself, when the queue is full.
    pub(crate) fn push(&mut self, value: T) -> Result<(), T> {
        if self.free_len() == 0 {
            return Err(value);
        }
        self.ring.slots[self.tail & self.ring.mask].with_mut(|slot| {
            // SAFETY: the slot at `tail` is free (`free_len` saw the consumer's head past it), and only this end
            // writes free slots; the consumer will not read it until the store of `tail` below.
            unsafe { (*slot).write(value) };
        });
        self.tail = self.tail.wrapping_add(1);
        self.ring.tail.store(self.tail, Ordering::Release);
        Ok(())
    }

    /// How many values can be pushed now without the queue being full.
    pub(crate) fn free_len(&mut self) -> usize {
        let capacity = self.ring.capacity();
        if self.tail.wrapping_sub(self.cached_head) == capacity {
            self.cached_head = self.ring.head.load(Ordering::Acquire);
        }
        capacity - self.tail.wrapping_sub(self.cached_head)
    }
}

/// The end that pops values, owned by one thread.
pub(crate) struct Consumer<T> {
    ring: Arc<Ring<T>>,
    /// The ring's `head`, which only this end writes.
    head: usize,
    /// The producer's `tail` as last read: values before it are pushed for sure.
    cached_tail: usize,
}

impl<T> Consumer<T> {
    /// Pops the oldest value, or `None` if the queue is empty.
    pub(crate) fn pop(&mut self) -> Option<T> {
        if self.len() == 0 {
            return None;
        }
        let value = self.ring.slots[self.head & self.ring.mask].with_mut(|slot| {
            // SAFETY: the slot at `head` holds a value (`len` saw the producer's tail past it), which the
            // producer will not touch again until the store of `head` below, and which is read once.
            unsafe { (*slot).assume_init_read() }
        });
        self.head = self.head.wrapping_add(1);
        self.ring.head.store(self.head, Ordering::Release);
        Some(value)
    }

    /// How many values can be popped now.
    pub(crate) fn len(&mut self) -> usize {
        if self.head == self.cached_tail {
            self.cached_tail = self.ring.tail.load(Ordering::Acquire);
        }
        self.cached_tail.wrapping_sub(self.head)
    }

    /// A handle that keeps the queue's memory alive, for the thread that must free it (never the audio thread).
    pub(crate) fn keep_alive(&self) -> KeptQueue<T> {
        KeptQueue(Arc::clone(&self.ring))
    }
}

/// Keeps a queue's memory alive while either end may still use it: dropped once both ends are gone, so that the
/// last end dropped, on whatever thread, never frees it.
pub(crate) struct KeptQueue<T>(Arc<Ring<T>>);

impl<T> KeptQueue<T> {
    /// Whether an end of the queue is still alive.
    pub(crate) fn is_in_use(&self) -> bool {
        Arc::strong_count(&self.0) > 1
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::*;

    #[test]
    fn values_come_out_in_the_order_they_went_in() {
        let (mut producer, mut consumer) = queue(4);
        for value in 0..3 {
            assert!(producer.push(value).is_ok());
        }
        assert_eq!(consumer.pop(), Some(0));
        assert_eq!(consumer.pop(), Some(1));
        assert_eq!(consumer.pop(), Some(2));
        assert_eq!(consumer.pop(), None);
    }

    #[test]
    fn a_full_queue_gives_the_value_back_until_one_is_popped() {
        let (mut producer, mut consumer) = queue(2);
        assert!(producer.push(1).is_ok());
        assert!(producer.push(2).is_ok());
        assert_eq!(producer.push(3), Err(3));
        assert_eq!(consumer.pop(), Some(1));
        assert!(producer.push(3).is_ok());
        assert_eq!(producer.free_len(), 0);
    }

    #[test]
    fn capacity_is_rounded_up_to_a_power_of_two() {
        let (mut producer, _consumer) = queue::<u8>(5);
        assert_eq!(producer.free_len(), 8);
    }

    #[test]
    fn values_left_in_the_queue_are_dropped_once() {
        let value = std::sync::Arc::new(());
        let (mut producer, consumer) = queue(4);
        assert!(producer.push(std::sync::Arc::clone(&value)).is_ok());
        assert!(producer.push(std::sync::Arc::clone(&value)).is_ok());
        drop(producer);
        drop(consumer);
        assert_eq!(std::sync::Arc::strong_count(&value), 1);
    }

    #[test]
    fn a_kept_queue_is_in_use_until_both_ends_are_dropped() {
        let (producer, consumer) = queue::<u8>(1);
        let kept = consumer.keep_alive();
        drop(producer);
        assert!(kept.is_in_use());
        drop(consumer);
        assert!(!kept.is_in_use());
    }

    #[test]
    fn values_cross_threads_in_order() {
        const VALUES: usize = if cfg!(miri) { 200 } else { 100_000 };
        let (mut producer, mut consumer) = queue(16);
        let pusher = std::thread::spawn(move || {
            for value in 0..VALUES {
                let mut pending = value;
                while let Err(back) = producer.push(pending) {
                    pending = back;
                    std::thread::yield_now();
                }
            }
        });
        let mut expected = 0;
        while expected < VALUES {
            match consumer.pop() {
                Some(value) => {
                    assert_eq!(value, expected);
                    expected += 1;
                }
                None => std::thread::yield_now(),
            }
        }
        pusher.join().expect("the producer does not panic");
    }
}

#[cfg(all(test, loom))]
mod loom_tests {
    use super::*;

    /// A producer fills a queue of two while a consumer pops: every value arrives once, in order, and the
    /// values the consumer did not pop are dropped with the queue.
    #[test]
    fn values_arrive_once_in_order_across_a_full_queue() {
        loom::model(|| {
            let (mut producer, mut consumer) = queue(2);
            let pusher = loom::thread::spawn(move || {
                let mut pushed = 0;
                for value in 0..3 {
                    if producer.push(value).is_ok() {
                        pushed += 1;
                    }
                }
                pushed
            });
            let mut popped = Vec::new();
            for _ in 0..3 {
                if let Some(value) = consumer.pop() {
                    popped.push(value);
                }
            }
            let pushed = pusher.join().expect("the producer does not panic");
            while let Some(value) = consumer.pop() {
                popped.push(value);
            }
            assert_eq!(popped.len(), pushed);
            assert!(popped.windows(2).all(|pair| pair[0] < pair[1]));
        });
    }
}
