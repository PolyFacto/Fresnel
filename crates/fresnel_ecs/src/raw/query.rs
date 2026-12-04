//! Queries: iteration over the entities that have a given set of components.
//!
//! A query borrows its columns through their cells, so that the systems running at the same time
//! can query the same shared world, each of them borrowing the columns it writes.

use std::any::TypeId;

use crate::archetype::{Archetype, ColumnKey};
use crate::column::{ColumnCell, typed, typed_mut};
use crate::component::{Component, Components};
use crate::entity::Entity;
use crate::raw::access::Access;
use crate::world::World;

/// What a query reads and writes from each entity it visits.
///
/// A query is one term, or a tuple of up to 8 terms. The terms are:
///
/// - `&T`, to read the component `T`;
/// - `&mut T`, to write the component `T`;
/// - [`Entity`], to know which entity is visited.
///
/// A query visits the entities that have every component it names, and names each component and
/// [`Entity`] at most once. It is run by [`World::query`](crate::World::query), or by a system
/// through a [`Query`](crate::Query).
///
/// ```
/// use fresnel_ecs::{Component, Entity, World};
///
/// struct Position(f32);
/// impl Component for Position {}
///
/// struct Velocity(f32);
/// impl Component for Velocity {}
///
/// let mut world = World::new();
/// world.spawn((Position(0.0), Velocity(2.0)));
///
/// for (position, velocity) in world.query::<(&mut Position, &Velocity)>() {
///     position.0 += velocity.0;
/// }
/// for (entity, position) in world.query::<(Entity, &Position)>() {
///     assert_eq!(position.0, 2.0);
/// }
/// ```
pub trait QueryData: sealed::QueryImpl {}

impl<Q: sealed::QueryImpl> QueryData for Q {}

pub(crate) mod sealed {
    use super::{Access, Archetype, ColumnCell, ColumnKey, Components, TypeId};

    /// One term of a query, out of reach of other crates so that they cannot implement it.
    pub trait Term {
        /// What the term gives for each entity.
        type Item<'a>;
        /// The iterator over the column of the term in one archetype.
        type Iter<'a>: Iterator<Item = Self::Item<'a>>;

        /// The type the term reads or writes, to find the queries that name it twice.
        fn type_id() -> TypeId;

        /// The column of the term, or `None` if no archetype can have it.
        fn key(components: &Components) -> Option<ColumnKey>;

        /// Adds what the term reads and writes to `access`.
        fn access(access: &mut Access);

        /// Iterates over the column of the term in one archetype, through its cell.
        ///
        /// # Safety
        ///
        /// While the iterator lives, no other reference to the column exists if the term writes
        /// it, and no mutable reference to it exists if the term reads it.
        unsafe fn iter(column: &ColumnCell) -> Self::Iter<'_>;
    }

    /// What a [`QueryData`](super::QueryData) does, out of reach of other crates so that they
    /// cannot implement it.
    pub trait QueryImpl {
        /// What the query gives for each entity.
        type Item<'a>;
        /// The iterator over the entities of one archetype.
        type Iter<'a>: Iterator<Item = Self::Item<'a>>;
        /// The columns the query reads and writes.
        type Keys: Copy;

        /// The columns of the query, or `None` if no archetype can have all of them.
        ///
        /// # Panics
        ///
        /// Panics if the query names a component or [`Entity`](crate::Entity) twice.
        fn keys(components: &Components) -> Option<Self::Keys>;

        /// Adds what the query reads and writes to `access`.
        ///
        /// # Panics
        ///
        /// Panics if the query names a component or [`Entity`](crate::Entity) twice, or if
        /// `access` already reads a component the query writes, or writes a component the query
        /// reads or writes.
        fn access(access: &mut Access);

        /// Iterates over the entities of `archetype`, or returns `None` if it does not have every
        /// column of `keys`.
        ///
        /// # Safety
        ///
        /// While the iterator lives, no other reference to the columns the query writes exists,
        /// and no mutable reference to the columns it reads exists.
        unsafe fn iter(archetype: &Archetype, keys: Self::Keys) -> Option<Self::Iter<'_>>;
    }
}

use sealed::{QueryImpl, Term};

impl<T: Component> Term for &T {
    type Item<'a> = &'a T;
    type Iter<'a> = std::slice::Iter<'a, T>;

    fn type_id() -> TypeId {
        TypeId::of::<T>()
    }

    fn key(components: &Components) -> Option<ColumnKey> {
        components.id::<T>().map(ColumnKey::Component)
    }

    fn access(access: &mut Access) {
        access.read_component::<T>();
    }

    unsafe fn iter(column: &ColumnCell) -> Self::Iter<'_> {
        typed::<T>(&**column.get()).iter()
    }
}

impl<T: Component> Term for &mut T {
    type Item<'a> = &'a mut T;
    type Iter<'a> = std::slice::IterMut<'a, T>;

    fn type_id() -> TypeId {
        TypeId::of::<T>()
    }

    fn key(components: &Components) -> Option<ColumnKey> {
        components.id::<T>().map(ColumnKey::Component)
    }

    fn access(access: &mut Access) {
        access.write_component::<T>();
    }

    unsafe fn iter(column: &ColumnCell) -> Self::Iter<'_> {
        // SAFETY: the caller guarantees that no other reference to the column exists while the
        // iterator lives.
        let column = unsafe { column.borrow_mut() };
        typed_mut::<T>(&mut **column).iter_mut()
    }
}

impl Term for Entity {
    type Item<'a> = Entity;
    type Iter<'a> = std::iter::Copied<std::slice::Iter<'a, Entity>>;

    fn type_id() -> TypeId {
        TypeId::of::<Entity>()
    }

    fn key(_components: &Components) -> Option<ColumnKey> {
        Some(ColumnKey::Entities)
    }

    // The column of the entities changes only through an exclusive borrow of the world: no
    // system writes it.
    fn access(_access: &mut Access) {}

    unsafe fn iter(column: &ColumnCell) -> Self::Iter<'_> {
        typed::<Entity>(&**column.get()).iter().copied()
    }
}

impl<T: Term> QueryImpl for T {
    type Item<'a> = T::Item<'a>;
    type Iter<'a> = T::Iter<'a>;
    type Keys = ColumnKey;

    fn keys(components: &Components) -> Option<Self::Keys> {
        T::key(components)
    }

    fn access(access: &mut Access) {
        T::access(access);
    }

    unsafe fn iter(archetype: &Archetype, keys: Self::Keys) -> Option<Self::Iter<'_>> {
        let column = archetype.column_cell(archetype.column_index(keys)?);
        // SAFETY: the caller guarantees that the column is not borrowed in a way that conflicts
        // with the term while the iterator lives.
        Some(unsafe { T::iter(column) })
    }
}

/// Checks that a query names each type at most once.
///
/// # Panics
///
/// Panics if `type_ids` holds a type twice.
fn assert_distinct(type_ids: &[TypeId]) {
    for (index, type_id) in type_ids.iter().enumerate() {
        assert!(
            !type_ids[index + 1..].contains(type_id),
            "a query names each component and `Entity` at most once"
        );
    }
}

/// Iterates over several columns of one archetype at once, which all have the same length.
///
/// `pub` only so that the sealed traits of the crate can name it: the module is private.
pub struct Zip<T>(T);

/// Implements [`QueryData`] for the tuple of the given terms, each named by a type and a binding.
macro_rules! impl_query {
    ($count:literal: $($term:ident $value:ident),+) => {
        impl<$($term: Iterator),+> Iterator for Zip<($($term,)+)> {
            type Item = ($($term::Item,)+);

            fn next(&mut self) -> Option<Self::Item> {
                let ($($value,)+) = &mut self.0;
                Some(($($value.next()?,)+))
            }
        }

        impl<$($term: Term),+> QueryImpl for ($($term,)+) {
            type Item<'a> = ($($term::Item<'a>,)+);
            type Iter<'a> = Zip<($($term::Iter<'a>,)+)>;
            type Keys = [ColumnKey; $count];

            fn keys(components: &Components) -> Option<Self::Keys> {
                assert_distinct(&[$($term::type_id()),+]);
                Some([$($term::key(components)?),+])
            }

            fn access(access: &mut Access) {
                assert_distinct(&[$($term::type_id()),+]);
                $($term::access(access);)+
            }

            unsafe fn iter(archetype: &Archetype, keys: Self::Keys) -> Option<Self::Iter<'_>> {
                let [$($value),+] = keys;
                $(let $value = archetype.column_cell(archetype.column_index($value)?);)+
                Some(Zip(($(
                    // SAFETY: the terms name distinct columns, checked by `keys`, and the caller
                    // guarantees that no other borrow of these columns conflicts with the terms
                    // while the iterator lives.
                    unsafe { $term::iter($value) },
                )+)))
            }
        }
    };
}

impl_query!(1: A a);
impl_query!(2: A a, B b);
impl_query!(3: A a, B b, C c);
impl_query!(4: A a, B b, C c, D d);
impl_query!(5: A a, B b, C c, D d, E e);
impl_query!(6: A a, B b, C c, D d, E e, F f);
impl_query!(7: A a, B b, C c, D d, E e, F f, G g);
impl_query!(8: A a, B b, C c, D d, E e, F f, G g, H h);

/// The iterator over the entities that have every component of the query `Q`, archetype by
/// archetype, returned by [`World::query`](crate::World::query) and
/// [`Query::iter_mut`](crate::Query::iter_mut).
pub struct QueryIter<'w, Q: QueryData> {
    archetypes: std::slice::Iter<'w, Archetype>,
    /// The columns of the query, or `None` if no archetype has all of them.
    keys: Option<Q::Keys>,
    /// The iterator over the archetype being visited.
    current: Option<Q::Iter<'w>>,
}

impl<'w, Q: QueryData> QueryIter<'w, Q> {
    /// Iterates over the entities of `archetypes` that have every component of `Q`.
    ///
    /// # Safety
    ///
    /// For `'w`, no other reference to the columns `Q` writes exists, and no mutable reference to
    /// the columns `Q` reads exists.
    ///
    /// # Panics
    ///
    /// Panics if `Q` names a component or [`Entity`] twice.
    pub(crate) unsafe fn new(archetypes: &'w [Archetype], components: &Components) -> Self {
        Self {
            archetypes: archetypes.iter(),
            keys: Q::keys(components),
            current: None,
        }
    }
}

impl<'w, Q: QueryData> Iterator for QueryIter<'w, Q> {
    type Item = Q::Item<'w>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(current) = &mut self.current
                && let Some(item) = current.next()
            {
                return Some(item);
            }
            let keys = self.keys?;
            let archetype = self.archetypes.next()?;
            // SAFETY: `new` makes its caller guarantee that the columns of `Q` are not borrowed
            // in a way that conflicts with `Q` for `'w`, which the iterator does not outlive.
            self.current = unsafe { Q::iter(archetype, keys) };
        }
    }
}

/// Iterates over the entities of `world` that have every component of `Q`, through an exclusive
/// borrow of the world.
///
/// # Panics
///
/// Panics if `Q` names a component or [`Entity`] twice.
pub(crate) fn query_world<Q: QueryData>(world: &mut World) -> QueryIter<'_, Q> {
    let world: &World = world;
    // SAFETY: the world is borrowed exclusively for as long as the iterator lives, so no other
    // reference to its columns exists.
    unsafe { QueryIter::new(world.archetypes(), world.components()) }
}
