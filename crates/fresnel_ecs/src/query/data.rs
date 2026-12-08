//! What a query reads and writes for each entity: component references, optional components, entity handles,
//! and tuples of them.
//!
//! For each archetype a query visits, every element finds its column once (its *plan*), then takes a slice of
//! it (its *batch*), and yields one item per row by advancing through its slice. The per-entity work is reading
//! the next value of a few slices.

use std::mem;

use crate::access::Access;
use crate::archetype::Archetype;
use crate::column::{typed, typed_mut};
use crate::component::{Component, ComponentId, Components};
use crate::entity::Entity;
use crate::table::Table;

use sealed::{Fetch, ReadOnlyFetch};

/// Why a batch always has a value left when asked for one: rows are counted, and every slice has one per row.
const ONE_PER_ROW: &str = "a batch holds one value per remaining row";

/// What a [`Query`](crate::Query) yields for each entity it visits.
///
/// | Type | Yields | Entities visited |
/// |---|---|---|
/// | `&C` | `&C` | Those that have `C` |
/// | `&mut C` | `&mut C` | Those that have `C` |
/// | `Option<Q>` | `Some` of what `Q` yields, or `None` | All, whether `Q` matches or not |
/// | [`Entity`] | The entity's handle | All |
/// | `(Q1, Q2, ..)`, up to 8 | A tuple of what each yields | Those that every element visits |
///
/// A query names each component at most once: `(&mut Position, &Position)` would hand out a mutable and a
/// shared reference to the same value, and is rejected when the query is created.
///
/// Implemented by the engine only (sealed).
pub trait QueryData: Fetch {}

/// [`QueryData`] that only reads: no `&mut C` anywhere. Such a query can iterate over a shared `&World`.
///
/// A query that writes needs the world borrowed exclusively, through
/// [`QueryState::iter_mut`](crate::QueryState::iter_mut):
///
/// ```compile_fail
/// # struct Health(u32); impl fresnel_ecs::Component for Health {}
/// let mut world = fresnel_ecs::World::new();
/// let mut damage = fresnel_ecs::QueryState::<&mut Health>::new(&mut world);
/// for health in damage.iter(&world) { // error: `&mut Health` is not `ReadOnlyQueryData`
///     health.0 -= 1;
/// }
/// ```
///
/// Implemented by the engine only (sealed).
pub trait ReadOnlyQueryData: QueryData + ReadOnlyFetch {}

/// The item a query of `Q` yields, borrowing the world for `'w`.
pub type QueryItem<'w, Q> = <Q as Fetch>::Item<'w>;

pub(crate) mod sealed {
    use crate::access::Access;
    use crate::archetype::Archetype;
    use crate::component::{ComponentId, Components};
    use crate::table::Table;

    /// The operations of [`QueryData`](super::QueryData), hidden from its users.
    pub trait Fetch {
        /// The component ids the element names, resolved once when the query is created.
        type Ids: Copy + Send + Sync + 'static;
        /// Where the element finds its data in the table of one matching archetype.
        type Plan: Copy + Send + Sync + 'static;
        /// The element's data for a run of rows of one table.
        type Batch<'w>: Send;
        /// What the element yields for one row.
        type Item<'w>;

        /// Registers the components the element names, and returns their ids.
        fn register(components: &mut Components) -> Self::Ids;

        /// Adds the components the element reads and writes to `access`.
        fn accessed(ids: Self::Ids, access: &mut Access<ComponentId>);

        /// Where the element finds its data in `archetype`, or `None` if it does not visit the archetype's
        /// entities.
        fn plan(ids: Self::Ids, archetype: &Archetype) -> Option<Self::Plan>;

        /// The element's batch for every row of `table`, the table `plan` was computed for.
        ///
        /// # Safety
        ///
        /// While the batch and the items taken from it are alive (`'w`), no other reference to the columns of
        /// `table` the element writes may exist, and no mutable reference to the columns it reads.
        unsafe fn batch<'w>(plan: Self::Plan, table: &'w Table) -> Self::Batch<'w>;

        /// The rows before `mid`, and the rows from `mid` on.
        fn split<'w>(batch: Self::Batch<'w>, mid: usize) -> (Self::Batch<'w>, Self::Batch<'w>);

        /// The item of the first row of `batch`, which then starts at the next row.
        fn next<'w>(batch: &mut Self::Batch<'w>) -> Self::Item<'w>;
    }

    /// Marks the elements of [`ReadOnlyQueryData`](super::ReadOnlyQueryData), hidden from its users: their
    /// [`Fetch::batch`] writes nothing.
    pub trait ReadOnlyFetch: Fetch {}
}

/// The first value of `slice`, which then starts at the second.
fn take_first<'w, T>(slice: &mut &'w [T]) -> &'w T {
    let (first, rest) = slice.split_first().expect(ONE_PER_ROW);
    *slice = rest;
    first
}

/// The first value of `slice`, which then starts at the second.
fn take_first_mut<'w, T>(slice: &mut &'w mut [T]) -> &'w mut T {
    let (first, rest) = mem::take(slice).split_first_mut().expect(ONE_PER_ROW);
    *slice = rest;
    first
}

impl<C: Component> Fetch for &C {
    type Ids = ComponentId;
    type Plan = usize;
    type Batch<'w> = &'w [C];
    type Item<'w> = &'w C;

    fn register(components: &mut Components) -> Self::Ids {
        components.register_type::<C>()
    }

    fn accessed(id: Self::Ids, access: &mut Access<ComponentId>) {
        access.add_read(id);
    }

    fn plan(id: Self::Ids, archetype: &Archetype) -> Option<Self::Plan> {
        archetype.column_of(id)
    }

    unsafe fn batch<'w>(plan: Self::Plan, table: &'w Table) -> Self::Batch<'w> {
        typed::<C>(table.column(plan))
    }

    fn split<'w>(batch: Self::Batch<'w>, mid: usize) -> (Self::Batch<'w>, Self::Batch<'w>) {
        batch.split_at(mid)
    }

    fn next<'w>(batch: &mut Self::Batch<'w>) -> Self::Item<'w> {
        take_first(batch)
    }
}

impl<C: Component> ReadOnlyFetch for &C {}
impl<C: Component> QueryData for &C {}
impl<C: Component> ReadOnlyQueryData for &C {}

impl<C: Component> Fetch for &mut C {
    type Ids = ComponentId;
    type Plan = usize;
    type Batch<'w> = &'w mut [C];
    type Item<'w> = &'w mut C;

    fn register(components: &mut Components) -> Self::Ids {
        <&C>::register(components)
    }

    fn accessed(id: Self::Ids, access: &mut Access<ComponentId>) {
        access.add_write(id);
    }

    fn plan(id: Self::Ids, archetype: &Archetype) -> Option<Self::Plan> {
        <&C>::plan(id, archetype)
    }

    unsafe fn batch<'w>(plan: Self::Plan, table: &'w Table) -> Self::Batch<'w> {
        // SAFETY: the caller guarantees that no other reference to this column, which the element writes,
        // exists while the batch is alive.
        let column = unsafe { table.column_unchecked_mut(plan) };
        typed_mut::<C>(column).as_mut_slice()
    }

    fn split<'w>(batch: Self::Batch<'w>, mid: usize) -> (Self::Batch<'w>, Self::Batch<'w>) {
        batch.split_at_mut(mid)
    }

    fn next<'w>(batch: &mut Self::Batch<'w>) -> Self::Item<'w> {
        take_first_mut(batch)
    }
}

impl<C: Component> QueryData for &mut C {}

impl Fetch for Entity {
    type Ids = ();
    type Plan = ();
    type Batch<'w> = &'w [Entity];
    type Item<'w> = Entity;

    fn register(_: &mut Components) -> Self::Ids {}

    fn accessed((): Self::Ids, _: &mut Access<ComponentId>) {}

    fn plan((): Self::Ids, _: &Archetype) -> Option<Self::Plan> {
        Some(())
    }

    unsafe fn batch<'w>((): Self::Plan, table: &'w Table) -> Self::Batch<'w> {
        table.entities()
    }

    fn split<'w>(batch: Self::Batch<'w>, mid: usize) -> (Self::Batch<'w>, Self::Batch<'w>) {
        batch.split_at(mid)
    }

    fn next<'w>(batch: &mut Self::Batch<'w>) -> Self::Item<'w> {
        *take_first(batch)
    }
}

impl ReadOnlyFetch for Entity {}
impl QueryData for Entity {}
impl ReadOnlyQueryData for Entity {}

impl<Q: Fetch> Fetch for Option<Q> {
    type Ids = Q::Ids;
    type Plan = Option<Q::Plan>;
    type Batch<'w> = Option<Q::Batch<'w>>;
    type Item<'w> = Option<Q::Item<'w>>;

    fn register(components: &mut Components) -> Self::Ids {
        Q::register(components)
    }

    fn accessed(ids: Self::Ids, access: &mut Access<ComponentId>) {
        Q::accessed(ids, access);
    }

    fn plan(ids: Self::Ids, archetype: &Archetype) -> Option<Self::Plan> {
        Some(Q::plan(ids, archetype))
    }

    unsafe fn batch<'w>(plan: Self::Plan, table: &'w Table) -> Self::Batch<'w> {
        // SAFETY: the caller's guarantee covers the columns of `Q`, which are this element's.
        plan.map(|plan| unsafe { Q::batch(plan, table) })
    }

    fn split<'w>(batch: Self::Batch<'w>, mid: usize) -> (Self::Batch<'w>, Self::Batch<'w>) {
        match batch {
            Some(batch) => {
                let (before, after) = Q::split(batch, mid);
                (Some(before), Some(after))
            }
            None => (None, None),
        }
    }

    fn next<'w>(batch: &mut Self::Batch<'w>) -> Self::Item<'w> {
        batch.as_mut().map(Q::next)
    }
}

impl<Q: ReadOnlyFetch> ReadOnlyFetch for Option<Q> {}
impl<Q: QueryData> QueryData for Option<Q> {}
impl<Q: ReadOnlyQueryData> ReadOnlyQueryData for Option<Q> {}

/// Implements [`QueryData`] and [`ReadOnlyQueryData`] for a tuple of elements, named by type parameter and
/// binding.
macro_rules! impl_query_data {
    ($(($element:ident, $value:ident)),+) => {
        impl<$($element: Fetch),+> Fetch for ($($element,)+) {
            type Ids = ($($element::Ids,)+);
            type Plan = ($($element::Plan,)+);
            type Batch<'w> = ($($element::Batch<'w>,)+);
            type Item<'w> = ($($element::Item<'w>,)+);

            fn register(components: &mut Components) -> Self::Ids {
                ($($element::register(components),)+)
            }

            fn accessed(ids: Self::Ids, access: &mut Access<ComponentId>) {
                let ($($value,)+) = ids;
                $($element::accessed($value, access);)+
            }

            fn plan(ids: Self::Ids, archetype: &Archetype) -> Option<Self::Plan> {
                let ($($value,)+) = ids;
                Some(($($element::plan($value, archetype)?,)+))
            }

            unsafe fn batch<'w>(plan: Self::Plan, table: &'w Table) -> Self::Batch<'w> {
                let ($($value,)+) = plan;
                // SAFETY: the caller's guarantee covers the columns of every element; the elements name distinct
                // components (checked when the query is created), so their batches do not alias.
                unsafe { ($($element::batch($value, table),)+) }
            }

            fn split<'w>(batch: Self::Batch<'w>, mid: usize) -> (Self::Batch<'w>, Self::Batch<'w>) {
                let ($($value,)+) = batch;
                $(let $value = $element::split($value, mid);)+
                (($($value.0,)+), ($($value.1,)+))
            }

            fn next<'w>(batch: &mut Self::Batch<'w>) -> Self::Item<'w> {
                let ($($value,)+) = batch;
                ($($element::next($value),)+)
            }
        }

        impl<$($element: ReadOnlyFetch),+> ReadOnlyFetch for ($($element,)+) {}
        impl<$($element: QueryData),+> QueryData for ($($element,)+) {}
        impl<$($element: ReadOnlyQueryData),+> ReadOnlyQueryData for ($($element,)+) {}
    };
}

impl_query_data!((A, a));
impl_query_data!((A, a), (B, b));
impl_query_data!((A, a), (B, b), (C, c));
impl_query_data!((A, a), (B, b), (C, c), (D, d));
impl_query_data!((A, a), (B, b), (C, c), (D, d), (E, e));
impl_query_data!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f));
impl_query_data!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f), (G, g));
impl_query_data!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h)
);
