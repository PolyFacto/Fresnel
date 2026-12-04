//! Queries: iteration over the entities that have a given set of components.

use std::any::TypeId;

use crate::archetype::{Archetype, ColumnKey};
use crate::column::{Column, typed, typed_mut};
use crate::component::{Component, Components};
use crate::entity::Entity;

/// What a query reads and writes from each entity it visits.
///
/// A query is one term, or a tuple of up to 8 terms. The terms are:
///
/// - `&T`, to read the component `T`;
/// - `&mut T`, to write the component `T`;
/// - [`Entity`], to know which entity is visited.
///
/// A query visits the entities that have every component it names, and names each component and
/// [`Entity`] at most once.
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
pub trait Query: sealed::QueryImpl {}

impl<Q: sealed::QueryImpl> Query for Q {}

pub(crate) mod sealed {
    use super::{Archetype, Column, ColumnKey, Components, TypeId};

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

        /// Iterates over `column`, the column of the term in one archetype.
        fn iter(column: &mut dyn Column) -> Self::Iter<'_>;
    }

    /// What a [`Query`](super::Query) does, out of reach of other crates so that they cannot
    /// implement it.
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

        /// Iterates over the entities of `archetype`, or returns `None` if it does not have every
        /// column of `keys`.
        fn iter(archetype: &mut Archetype, keys: Self::Keys) -> Option<Self::Iter<'_>>;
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

    fn iter(column: &mut dyn Column) -> Self::Iter<'_> {
        typed::<T>(column).iter()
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

    fn iter(column: &mut dyn Column) -> Self::Iter<'_> {
        typed_mut::<T>(column).iter_mut()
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

    fn iter(column: &mut dyn Column) -> Self::Iter<'_> {
        typed::<Entity>(column).iter().copied()
    }
}

impl<T: Term> QueryImpl for T {
    type Item<'a> = T::Item<'a>;
    type Iter<'a> = T::Iter<'a>;
    type Keys = ColumnKey;

    fn keys(components: &Components) -> Option<Self::Keys> {
        T::key(components)
    }

    fn iter(archetype: &mut Archetype, keys: Self::Keys) -> Option<Self::Iter<'_>> {
        let index = archetype.column_index(keys)?;
        Some(T::iter(archetype.column_mut(index)))
    }
}

/// Iterates over several columns of one archetype at once, which all have the same length.
///
/// `pub` only so that the sealed traits of the crate can name it: the module is private.
pub struct Zip<T>(T);

/// Implements [`Query`] for the tuple of the given terms, each named by a type and a binding.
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
                let type_ids = [$($term::type_id()),+];
                for (index, type_id) in type_ids.iter().enumerate() {
                    assert!(
                        !type_ids[index + 1..].contains(type_id),
                        "a query names each component and `Entity` at most once"
                    );
                }
                Some([$($term::key(components)?),+])
            }

            fn iter(archetype: &mut Archetype, keys: Self::Keys) -> Option<Self::Iter<'_>> {
                let [$($value),+] = keys;
                let indices = [$(archetype.column_index($value)?),+];
                let [$($value),+] = archetype
                    .columns_mut()
                    .get_disjoint_mut(indices)
                    .expect("the terms of a query name distinct columns, checked by `keys`");
                Some(Zip(($($term::iter(&mut **$value),)+)))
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

/// The iterator returned by [`World::query`](crate::World::query): visits each entity that has
/// every component of the query `Q`, archetype by archetype.
pub struct QueryIter<'w, Q: Query> {
    archetypes: std::slice::IterMut<'w, Archetype>,
    /// The columns of the query, or `None` if no archetype has all of them.
    keys: Option<Q::Keys>,
    /// The iterator over the archetype being visited.
    current: Option<Q::Iter<'w>>,
}

impl<'w, Q: Query> QueryIter<'w, Q> {
    pub(crate) fn new(
        archetypes: std::slice::IterMut<'w, Archetype>,
        components: &Components,
    ) -> Self {
        Self {
            archetypes,
            keys: Q::keys(components),
            current: None,
        }
    }
}

impl<'w, Q: Query> Iterator for QueryIter<'w, Q> {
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
            self.current = Q::iter(archetype, keys);
        }
    }
}
