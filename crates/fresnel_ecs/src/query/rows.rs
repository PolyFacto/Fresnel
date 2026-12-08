//! The rows a query visits: one run of rows per matching archetype, visited in sequence or in parallel.

use fresnel_jobs::{JobSystem, Splittable};

use crate::archetype::{Archetype, ArchetypeId};
use crate::table::Table;

use super::data::{QueryData, QueryItem};

/// An archetype a query visits, and where each of its elements finds its data there.
pub(super) struct Matched<P> {
    pub(super) archetype: ArchetypeId,
    pub(super) plan: P,
}

/// A run of rows of one table: what the query's elements read and write there, one item per row.
struct Rows<'w, Q: QueryData> {
    len: usize,
    batch: Q::Batch<'w>,
}

impl<'w, Q: QueryData> Rows<'w, Q> {
    /// Every row of `table`, the table of the archetype `plan` was computed for.
    ///
    /// # Safety
    ///
    /// As [`Fetch::batch`](super::data::sealed::Fetch::batch): while the rows and their items are alive, no
    /// other reference to the columns `Q` writes may exist, and no mutable reference to the columns it reads.
    unsafe fn new(plan: Q::Plan, table: &'w Table) -> Self {
        Self {
            len: table.len(),
            // SAFETY: forwarded to the caller.
            batch: unsafe { Q::batch(plan, table) },
        }
    }
}

impl<'w, Q: QueryData> Iterator for Rows<'w, Q> {
    type Item = QueryItem<'w, Q>;

    fn next(&mut self) -> Option<Self::Item> {
        self.len = self.len.checked_sub(1)?;
        Some(Q::next(&mut self.batch))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.len, Some(self.len))
    }
}

impl<Q: QueryData> ExactSizeIterator for Rows<'_, Q> {}

impl<Q: QueryData> Splittable for Rows<'_, Q> {
    fn item_count(&self) -> usize {
        self.len
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        let (before, after) = Q::split(self.batch, mid);
        (
            Self {
                len: mid,
                batch: before,
            },
            Self {
                len: self.len - mid,
                batch: after,
            },
        )
    }
}

/// The items of every row of the `matched` archetypes, among the world's `archetypes`.
///
/// # Safety
///
/// While the items are alive (`'w`), no reference to the columns `Q` writes may exist besides them, and no
/// mutable reference to the columns it reads; `Q` names each component at most once.
pub(super) unsafe fn rows<'w, Q: QueryData>(
    archetypes: &'w [Archetype],
    matched: &[Matched<Q::Plan>],
) -> impl Iterator<Item = QueryItem<'w, Q>> {
    matched.iter().flat_map(move |matched| {
        let table = archetypes[matched.archetype.index()].table();
        // SAFETY: forwarded to the caller; each archetype is visited once, so its rows are taken once.
        unsafe { Rows::<Q>::new(matched.plan, table) }
    })
}

/// Calls `body` on the item of every row of the `matched` archetypes, among the world's `archetypes`, in
/// parallel on `jobs`.
///
/// The archetypes are split in halves recursively, each half running as a job; each archetype's rows are then
/// split into batches of `batch_len` rows.
///
/// # Safety
///
/// As [`rows`].
pub(super) unsafe fn for_each_parallel<'w, Q, F>(
    jobs: &JobSystem,
    archetypes: &'w [Archetype],
    matched: &[Matched<Q::Plan>],
    batch_len: usize,
    body: &F,
) where
    Q: QueryData,
    F: Fn(QueryItem<'w, Q>) + Sync,
{
    match matched {
        [] => {}
        [only] => {
            let table = archetypes[only.archetype.index()].table();
            // SAFETY: forwarded to the caller; the halves of a split hold distinct archetypes, so each
            // archetype's rows are taken once.
            let rows = unsafe { Rows::<Q>::new(only.plan, table) };
            jobs.parallel_for_split(rows, batch_len, |_, rows| rows.for_each(body));
        }
        _ => {
            let (before, after) = matched.split_at(matched.len() / 2);
            jobs.join(
                // SAFETY: forwarded to the caller, for a part of the archetypes each.
                || unsafe { for_each_parallel::<Q, F>(jobs, archetypes, before, batch_len, body) },
                // SAFETY: as above.
                || unsafe { for_each_parallel::<Q, F>(jobs, archetypes, after, batch_len, body) },
            );
        }
    }
}
