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
/// Each archetype's rows are split into batches of `batch_len` rows.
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
    let each_archetype = |rows: Rows<'w, Q>, ()| {
        jobs.parallel_for_split(rows, batch_len, |_, rows| rows.for_each(body));
    };
    // SAFETY: forwarded to the caller.
    unsafe { for_each_archetype::<Q, _, _>(jobs, archetypes, matched, (), &each_archetype) };
}

/// Writes `map` of the item of every row of the `matched` archetypes, among the world's `archetypes`, into
/// `out`, in parallel on `jobs`: `out[i]` receives the value of the `i`-th row [`rows`] yields.
///
/// Each archetype's rows are split into batches of `batch_len` rows, each with its slots of `out`, which holds
/// one slot per row ([`row_count`]).
///
/// # Safety
///
/// As [`rows`].
pub(super) unsafe fn map_parallel<'w, Q, T, M>(
    jobs: &JobSystem,
    archetypes: &'w [Archetype],
    matched: &[Matched<Q::Plan>],
    batch_len: usize,
    out: &mut [T],
    map: &M,
) where
    Q: QueryData,
    T: Send,
    M: Fn(QueryItem<'w, Q>) -> T + Sync,
{
    let each_archetype = |rows: Rows<'w, Q>, out: &mut [T]| {
        let rows = RowsInto { rows, out };
        jobs.parallel_for_split(rows, batch_len, |_, batch| {
            for (item, slot) in batch.rows.zip(batch.out) {
                *slot = map(item);
            }
        });
    };
    // SAFETY: forwarded to the caller.
    unsafe { for_each_archetype::<Q, _, _>(jobs, archetypes, matched, out, &each_archetype) };
}

/// Number of rows of the `matched` archetypes, among the world's `archetypes`.
pub(super) fn row_count<P>(archetypes: &[Archetype], matched: &[Matched<P>]) -> usize {
    matched
        .iter()
        .map(|matched| archetypes[matched.archetype.index()].table().len())
        .sum()
}

/// What a parallel loop over rows writes, cut along with them: nothing, or one slot per row.
trait RowOutput: Send + Sized {
    /// The output of the rows before `mid`, and of the rows from `mid` on.
    fn split_at(self, mid: usize) -> (Self, Self);
}

impl RowOutput for () {
    fn split_at(self, _mid: usize) -> (Self, Self) {
        ((), ())
    }
}

impl<T: Send> RowOutput for &mut [T] {
    fn split_at(self, mid: usize) -> (Self, Self) {
        self.split_at_mut(mid)
    }
}

/// A run of rows and the slots their values go to, cut together.
struct RowsInto<'w, 'o, Q: QueryData, T> {
    rows: Rows<'w, Q>,
    out: &'o mut [T],
}

impl<Q: QueryData, T: Send> Splittable for RowsInto<'_, '_, Q, T> {
    fn item_count(&self) -> usize {
        self.rows.len
    }

    fn split_at(self, mid: usize) -> (Self, Self) {
        let (rows_before, rows_after) = self.rows.split_at(mid);
        let (out_before, out_after) = self.out.split_at_mut(mid);
        (
            Self {
                rows: rows_before,
                out: out_before,
            },
            Self {
                rows: rows_after,
                out: out_after,
            },
        )
    }
}

/// Calls `each_archetype` with the rows of every one of the `matched` archetypes, among the world's
/// `archetypes`, and their part of `out`, in parallel on `jobs`.
///
/// The archetypes are split in halves recursively, each half running as a job, `out` cut at the same row.
///
/// # Safety
///
/// As [`rows`].
unsafe fn for_each_archetype<'w, Q, O, E>(
    jobs: &JobSystem,
    archetypes: &'w [Archetype],
    matched: &[Matched<Q::Plan>],
    out: O,
    each_archetype: &E,
) where
    Q: QueryData,
    O: RowOutput,
    E: Fn(Rows<'w, Q>, O) + Sync,
{
    match matched {
        [] => {}
        [only] => {
            let table = archetypes[only.archetype.index()].table();
            // SAFETY: forwarded to the caller; the halves of a split hold distinct archetypes, so each
            // archetype's rows are taken once.
            let rows = unsafe { Rows::<Q>::new(only.plan, table) };
            each_archetype(rows, out);
        }
        _ => {
            let (before, after) = matched.split_at(matched.len() / 2);
            let (out_before, out_after) = out.split_at(row_count(archetypes, before));
            jobs.join(
                // SAFETY: forwarded to the caller, for a part of the archetypes each.
                || unsafe {
                    for_each_archetype::<Q, O, E>(
                        jobs,
                        archetypes,
                        before,
                        out_before,
                        each_archetype,
                    )
                },
                // SAFETY: as above.
                || unsafe {
                    for_each_archetype::<Q, O, E>(
                        jobs,
                        archetypes,
                        after,
                        out_after,
                        each_archetype,
                    )
                },
            );
        }
    }
}
