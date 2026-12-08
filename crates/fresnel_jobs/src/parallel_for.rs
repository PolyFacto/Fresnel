//! Parallel loops over slices, split into batches.

use crate::job_system::JobSystem;
use crate::join::join_on;
use crate::worker::WorkerThread;

impl JobSystem {
    /// Calls `body` on consecutive batches of `items`, in parallel, and returns once every batch is done.
    ///
    /// Batches hold `batch_len` items (the last one may hold fewer; a `batch_len` of 0 counts as 1). `body`
    /// receives the index of the batch's first item in `items`, and the batch. Choose `batch_len` so that a
    /// batch takes at least a few microseconds: smaller batches spend more time in scheduling than in work.
    ///
    /// The slice is split in halves recursively with [`JobSystem::join`], so it allocates nothing. A slice that
    /// fits in one batch runs on the calling thread, without involving the pool.
    ///
    /// # Panics
    ///
    /// If `body` panics, the panic is resumed here once every batch has finished or stopped.
    ///
    /// ```
    /// let jobs = fresnel_jobs::JobSystem::new()?;
    /// let values: Vec<u64> = (0..1_000).collect();
    /// let total = std::sync::atomic::AtomicU64::new(0);
    /// jobs.parallel_for(&values, 100, |_first_index, batch| {
    ///     let sum = batch.iter().sum();
    ///     total.fetch_add(sum, std::sync::atomic::Ordering::Relaxed);
    /// });
    /// assert_eq!(total.into_inner(), 499_500);
    /// # Ok::<(), fresnel_jobs::Error>(())
    /// ```
    pub fn parallel_for<T, F>(&self, items: &[T], batch_len: usize, body: F)
    where
        T: Sync,
        F: Fn(usize, &[T]) + Sync,
    {
        self.for_each_batch(items, batch_len, &body);
    }

    /// Like [`JobSystem::parallel_for`], with mutable access to the items: each batch is borrowed by exactly
    /// one call of `body`.
    ///
    /// # Panics
    ///
    /// If `body` panics, the panic is resumed here once every batch has finished or stopped.
    ///
    /// ```
    /// let jobs = fresnel_jobs::JobSystem::new()?;
    /// let mut positions = vec![0.0_f32; 1_000];
    /// jobs.parallel_for_mut(&mut positions, 100, |first_index, batch| {
    ///     for (offset, position) in batch.iter_mut().enumerate() {
    ///         *position = (first_index + offset) as f32;
    ///     }
    /// });
    /// assert_eq!(positions[999], 999.0);
    /// # Ok::<(), fresnel_jobs::Error>(())
    /// ```
    pub fn parallel_for_mut<T, F>(&self, items: &mut [T], batch_len: usize, body: F)
    where
        T: Send,
        F: Fn(usize, &mut [T]) + Sync,
    {
        self.for_each_batch(items, batch_len, &body);
    }

    fn for_each_batch<S, F>(&self, items: S, batch_len: usize, body: &F)
    where
        S: Batches,
        F: Fn(usize, S) + Sync,
    {
        let batch_len = batch_len.max(1);
        if items.len() <= batch_len {
            body(0, items);
            return;
        }
        self.registry()
            .in_worker(|worker| split(worker, items, 0, batch_len, body));
    }
}

/// A slice that can be cut into batches sent to other threads: `&[T]` or `&mut [T]`.
trait Batches: Send + Sized {
    fn len(&self) -> usize;
    fn split_at(self, mid: usize) -> (Self, Self);
}

impl<T: Sync> Batches for &[T] {
    fn len(&self) -> usize {
        <[T]>::len(self)
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        <[T]>::split_at(self, mid)
    }
}

impl<T: Send> Batches for &mut [T] {
    fn len(&self) -> usize {
        <[T]>::len(self)
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        <[T]>::split_at_mut(self, mid)
    }
}

/// Runs `body` on the batches of `items`, whose first item is at `first_index` in the whole slice, by halves.
fn split<S, F>(worker: &WorkerThread, items: S, first_index: usize, batch_len: usize, body: &F)
where
    S: Batches,
    F: Fn(usize, S) + Sync,
{
    let len = items.len();
    if len <= batch_len {
        body(first_index, items);
        return;
    }
    // Cut on a batch boundary, so that batches are the same wherever the split happens.
    let mid = len.div_ceil(batch_len) / 2 * batch_len;
    let (left, right) = items.split_at(mid);
    join_on(
        worker,
        |worker| split(worker, left, first_index, batch_len, body),
        |worker| split(worker, right, first_index + mid, batch_len, body),
    );
}
