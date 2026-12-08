//! The rows a query visits: one run of rows per matching archetype, taken from the world's tables in shared or
//! exclusive mode, and visited in sequence or in parallel.

use std::mem;

use fresnel_jobs::{JobSystem, Splittable};

use crate::archetype::{Archetype, ArchetypeId};
use crate::table::Table;

use super::data::{QueryData, QueryItem, ReadOnlyQueryData};

/// An archetype a query visits, and where each of its elements finds its data there.
pub(super) struct Matched<P> {
    pub(super) archetype: ArchetypeId,
    pub(super) plan: P,
}

/// A run of rows of one table: what the query's elements read and write there, one item per row.
pub(super) struct Rows<'w, Q: QueryData> {
    len: usize,
    batch: Q::Batch<'w>,
}

impl<'w, Q: QueryData> Rows<'w, Q> {
    /// Every row of `table`, read through a shared reference.
    fn of_table(plan: Q::Plan, table: &'w Table) -> Self
    where
        Q: ReadOnlyQueryData,
    {
        Self {
            len: table.len(),
            batch: Q::batch(plan, table),
        }
    }

    /// Every row of `table`, read and written through an exclusive reference.
    fn of_table_mut(plan: Q::Plan, table: &'w mut Table) -> Self {
        let len = table.len();
        let (entities, columns) = table.parts_mut();
        let mut claimed = Q::claim(plan);
        for (index, column) in columns.iter_mut().enumerate() {
            // A column no element claims is handed back, and not used.
            let _ = Q::offer(&mut claimed, index, &mut **column);
        }
        Self {
            len,
            batch: Q::finish(claimed, entities),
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

/// The archetypes of a world, from which a query takes the rows of the archetypes it visits, in increasing id
/// order.
pub(super) trait Tables<'w, Q: QueryData>: Send + Sized {
    /// The rows of `matched`'s archetype, which comes after those taken so far.
    fn rows(&mut self, matched: &Matched<Q::Plan>) -> Rows<'w, Q>;

    /// The archetypes before `archetype`, and those from `archetype` on.
    fn split_at(self, archetype: ArchetypeId) -> (Self, Self);
}

/// Archetypes read through a shared reference, by queries that only read.
#[derive(Clone, Copy)]
pub(super) struct SharedTables<'w> {
    archetypes: &'w [Archetype],
}

impl<'w> SharedTables<'w> {
    pub(super) fn new(archetypes: &'w [Archetype]) -> Self {
        Self { archetypes }
    }
}

impl<'w, Q: ReadOnlyQueryData> Tables<'w, Q> for SharedTables<'w> {
    fn rows(&mut self, matched: &Matched<Q::Plan>) -> Rows<'w, Q> {
        let table = self.archetypes[matched.archetype.index()].table();
        Rows::of_table(matched.plan, table)
    }

    fn split_at(self, _: ArchetypeId) -> (Self, Self) {
        // Shared references can be copied: both halves see every archetype, and each takes only its own.
        (self, self)
    }
}

/// Archetypes borrowed exclusively, by queries that write.
///
/// Holds the archetypes not taken yet: taking one splits it off, so that the rows of every archetype taken can be
/// written at the same time, from several threads.
pub(super) struct ExclusiveTables<'w> {
    archetypes: &'w mut [Archetype],
    /// Index in the world of `archetypes[0]`.
    first: usize,
}

impl<'w> ExclusiveTables<'w> {
    pub(super) fn new(archetypes: &'w mut [Archetype]) -> Self {
        Self {
            archetypes,
            first: 0,
        }
    }
}

impl<'w, Q: QueryData> Tables<'w, Q> for ExclusiveTables<'w> {
    fn rows(&mut self, matched: &Matched<Q::Plan>) -> Rows<'w, Q> {
        let index = matched.archetype.index();
        let (_, rest) = mem::take(&mut self.archetypes).split_at_mut(index - self.first);
        let (archetype, rest) = rest
            .split_first_mut()
            .expect("queries take archetypes in increasing id order, each once");
        self.archetypes = rest;
        self.first = index + 1;
        Rows::of_table_mut(matched.plan, archetype.table_mut())
    }

    fn split_at(self, archetype: ArchetypeId) -> (Self, Self) {
        let index = archetype.index();
        let (before, after) = self.archetypes.split_at_mut(index - self.first);
        (
            Self {
                archetypes: before,
                first: self.first,
            },
            Self {
                archetypes: after,
                first: index,
            },
        )
    }
}

/// Calls `body` on every row of the `matched` archetypes of `tables`, in parallel on `jobs`.
///
/// The archetypes are split in halves recursively, each half running as a job; each archetype's rows are then
/// split into batches of `batch_len` rows.
pub(super) fn for_each_parallel<'w, Q, T, F>(
    jobs: &JobSystem,
    mut tables: T,
    matched: &[Matched<Q::Plan>],
    batch_len: usize,
    body: &F,
) where
    Q: QueryData,
    T: Tables<'w, Q>,
    F: Fn(QueryItem<'w, Q>) + Sync,
{
    match matched {
        [] => {}
        [only] => {
            let rows = tables.rows(only);
            jobs.parallel_for_split(rows, batch_len, |_, rows| rows.for_each(body));
        }
        _ => {
            let (before, after) = matched.split_at(matched.len() / 2);
            let (tables_before, tables_after) = tables.split_at(after[0].archetype);
            jobs.join(
                || for_each_parallel(jobs, tables_before, before, batch_len, body),
                || for_each_parallel(jobs, tables_after, after, batch_len, body),
            );
        }
    }
}
