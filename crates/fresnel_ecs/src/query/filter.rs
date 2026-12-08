//! Query filters: conditions on the components an entity has, without reading them.

use std::marker::PhantomData;

use crate::archetype::Archetype;
use crate::component::{Component, ComponentId, Components};

use sealed::Matches;

/// Which entities a [`Query`](crate::Query) or a [`QueryState`](crate::QueryState) visits, beyond those its data
/// needs.
///
/// | Type | Entities visited |
/// |---|---|
/// | `()` (the default) | No condition |
/// | [`With<C>`] | Those that have `C` |
/// | [`Without<C>`] | Those that do not have `C` |
/// | `(F1, F2, ..)`, up to 8 | Those that every filter lets through |
///
/// Filters look at an archetype's components once, when the query first meets the archetype: they cost nothing
/// per entity.
///
/// Implemented by the engine only (sealed).
pub trait QueryFilter: Matches {}

/// Filter: visits only the entities that have `C`, without reading it.
///
/// ```
/// # struct Position; impl fresnel_ecs::Component for Position {}
/// # struct Enemy; impl fresnel_ecs::Component for Enemy {}
/// use fresnel_ecs::{QueryState, With, World};
///
/// let mut world = World::new();
/// world.spawn((Position, Enemy));
/// world.spawn((Position,));
/// let mut enemies = QueryState::<&Position, With<Enemy>>::new(&mut world);
/// assert_eq!(enemies.iter(&world).count(), 1);
/// ```
pub struct With<C>(PhantomData<C>);

/// Filter: visits only the entities that do not have `C`.
///
/// ```
/// # struct Position; impl fresnel_ecs::Component for Position {}
/// # struct Frozen; impl fresnel_ecs::Component for Frozen {}
/// use fresnel_ecs::{QueryState, Without, World};
///
/// let mut world = World::new();
/// world.spawn((Position, Frozen));
/// world.spawn((Position,));
/// let mut free = QueryState::<&Position, Without<Frozen>>::new(&mut world);
/// assert_eq!(free.iter(&world).count(), 1);
/// ```
pub struct Without<C>(PhantomData<C>);

pub(crate) mod sealed {
    use crate::archetype::Archetype;
    use crate::component::Components;

    /// The operations of [`QueryFilter`](super::QueryFilter), hidden from its users.
    pub trait Matches {
        /// The component ids the filter names, resolved once when the query is created.
        type Ids: Copy + Send + Sync + 'static;

        /// Registers the components the filter names, and returns their ids.
        fn register(components: &mut Components) -> Self::Ids;

        /// Whether the filter lets the entities of `archetype` through.
        fn matches(ids: Self::Ids, archetype: &Archetype) -> bool;
    }
}

impl Matches for () {
    type Ids = ();

    fn register(_: &mut Components) -> Self::Ids {}

    fn matches((): Self::Ids, _: &Archetype) -> bool {
        true
    }
}

impl QueryFilter for () {}

impl<C: Component> Matches for With<C> {
    type Ids = ComponentId;

    fn register(components: &mut Components) -> Self::Ids {
        components.register_type::<C>()
    }

    fn matches(id: Self::Ids, archetype: &Archetype) -> bool {
        archetype.column_of(id).is_some()
    }
}

impl<C: Component> QueryFilter for With<C> {}

impl<C: Component> Matches for Without<C> {
    type Ids = <With<C> as Matches>::Ids;

    fn register(components: &mut Components) -> Self::Ids {
        With::<C>::register(components)
    }

    fn matches(id: Self::Ids, archetype: &Archetype) -> bool {
        !With::<C>::matches(id, archetype)
    }
}

impl<C: Component> QueryFilter for Without<C> {}

/// Implements [`QueryFilter`] for a tuple of filters, named by type parameter and binding.
macro_rules! impl_query_filter {
    ($(($filter:ident, $value:ident)),+) => {
        impl<$($filter: Matches),+> Matches for ($($filter,)+) {
            type Ids = ($($filter::Ids,)+);

            fn register(components: &mut Components) -> Self::Ids {
                ($($filter::register(components),)+)
            }

            fn matches(ids: Self::Ids, archetype: &Archetype) -> bool {
                let ($($value,)+) = ids;
                $($filter::matches($value, archetype))&&+
            }
        }

        impl<$($filter: QueryFilter),+> QueryFilter for ($($filter,)+) {}
    };
}

impl_query_filter!((A, a));
impl_query_filter!((A, a), (B, b));
impl_query_filter!((A, a), (B, b), (C, c));
impl_query_filter!((A, a), (B, b), (C, c), (D, d));
impl_query_filter!((A, a), (B, b), (C, c), (D, d), (E, e));
impl_query_filter!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f));
impl_query_filter!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f), (G, g));
impl_query_filter!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h)
);
