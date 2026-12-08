//! Queries: typed iteration over the entities that have a given set of components.

mod data;
mod filter;
mod rows;

use std::any;

use fresnel_jobs::JobSystem;

use crate::component::{Components, sort_finding_duplicate};
use crate::world::{World, WorldId};

pub use data::{QueryData, QueryItem, ReadOnlyQueryData};
pub use filter::{QueryFilter, With, Without};

use rows::{ExclusiveTables, Matched, SharedTables, Tables, for_each_parallel};

/// Iterates over the entities of a [`World`] that have the components `Q` names and pass the filter `F`,
/// yielding what `Q` asks for (see [`QueryData`] and [`QueryFilter`]).
///
/// A query is created once for a world, typically when the system that uses it starts, and reused every frame:
/// it remembers which archetypes match, and only examines the archetypes created since its last use.
///
/// ```
/// use fresnel_ecs::{Component, Entity, Query, Without, World};
///
/// struct Position { x_m: f32 }
/// impl Component for Position {}
/// struct Velocity { x_m_per_s: f32 }
/// impl Component for Velocity {}
/// struct Frozen;
/// impl Component for Frozen {}
///
/// let mut world = World::new();
/// let moving = world.spawn((Position { x_m: 0.0 }, Velocity { x_m_per_s: 2.0 }));
/// world.spawn((Position { x_m: 0.0 }, Velocity { x_m_per_s: 2.0 }, Frozen));
///
/// let mut movers = Query::<(&mut Position, &Velocity), Without<Frozen>>::new(&mut world);
/// for (position, velocity) in movers.iter_mut(&mut world) {
///     position.x_m += velocity.x_m_per_s;
/// }
///
/// let mut positions = Query::<(Entity, &Position)>::new(&mut world);
/// for (entity, position) in positions.iter(&world) {
///     let expected = if entity == moving { 2.0 } else { 0.0 };
///     assert_eq!(position.x_m, expected);
/// }
/// ```
///
/// Rows are visited archetype by archetype, in an order that changes when entities are spawned, despawned or
/// moved: code whose result depends on the order sorts by [`Entity`](crate::Entity) first.
pub struct Query<Q: QueryData, F: QueryFilter = ()> {
    world: WorldId,
    data: Q::Ids,
    filter: F::Ids,
    /// How many of the world's archetypes were examined: the next update only examines the newer ones.
    examined: usize,
    /// The archetypes this query visits, in increasing id order.
    matched: Vec<Matched<Q::Plan>>,
}

impl<Q: QueryData, F: QueryFilter> Query<Q, F> {
    /// A query over `world`'s entities.
    ///
    /// # Panics
    ///
    /// If `Q` names the same component twice, as in `(&mut Position, &Position)`.
    #[must_use]
    pub fn new(world: &mut World) -> Self {
        let components = world.components_mut();
        let data = Q::register(components);
        let filter = F::register(components);
        reject_aliasing::<Q>(data, components);
        Self {
            world: world.id(),
            data,
            filter,
            examined: 0,
            matched: Vec::new(),
        }
    }

    /// The items of the entities this query visits, read through a shared reference to the world.
    ///
    /// # Panics
    ///
    /// If `world` is not the world this query was created for.
    pub fn iter<'w>(&mut self, world: &'w World) -> impl Iterator<Item = QueryItem<'w, Q>>
    where
        Q: ReadOnlyQueryData,
    {
        self.update(world);
        let mut tables = SharedTables::new(world.archetypes().as_slice());
        self.matched
            .iter()
            .flat_map(move |matched| Tables::<Q>::rows(&mut tables, matched))
    }

    /// The items of the entities this query visits, with mutable access to the components it writes.
    ///
    /// # Panics
    ///
    /// If `world` is not the world this query was created for.
    pub fn iter_mut<'w>(&mut self, world: &'w mut World) -> impl Iterator<Item = QueryItem<'w, Q>> {
        self.update(world);
        let mut tables = ExclusiveTables::new(world.archetypes_mut().as_mut_slice());
        self.matched
            .iter()
            .flat_map(move |matched| Tables::<Q>::rows(&mut tables, matched))
    }

    /// Calls `body` on the item of every entity this query visits, in parallel on `jobs`, and returns once
    /// every call is done.
    ///
    /// Archetypes are shared among the workers, and each archetype's rows are cut into batches of `batch_len`
    /// rows (see [`JobSystem::parallel_for`] to choose it). Each entity's item is handed to exactly one call:
    /// the result does not depend on which thread runs it, as long as `body` writes only that entity's
    /// components.
    ///
    /// # Panics
    ///
    /// If `world` is not the world this query was created for. If `body` panics, the panic is resumed here once
    /// every batch has finished or stopped.
    pub fn par_for_each<'w>(
        &mut self,
        world: &'w World,
        jobs: &JobSystem,
        batch_len: usize,
        body: impl Fn(QueryItem<'w, Q>) + Sync,
    ) where
        Q: ReadOnlyQueryData,
    {
        self.update(world);
        let tables = SharedTables::new(world.archetypes().as_slice());
        for_each_parallel::<Q, _, _>(jobs, tables, &self.matched, batch_len, &body);
    }

    /// Like [`Query::par_for_each`], with mutable access to the components the query writes.
    ///
    /// # Panics
    ///
    /// If `world` is not the world this query was created for. If `body` panics, the panic is resumed here once
    /// every batch has finished or stopped.
    ///
    /// ```
    /// # struct Health(u32); impl fresnel_ecs::Component for Health {}
    /// use fresnel_ecs::{Query, World};
    /// use fresnel_jobs::JobSystem;
    ///
    /// let jobs = JobSystem::new()?;
    /// let mut world = World::new();
    /// for _ in 0..1_000 {
    ///     world.spawn((Health(100),));
    /// }
    /// let mut damage = Query::<&mut Health>::new(&mut world);
    /// damage.par_for_each_mut(&mut world, &jobs, 256, |health| health.0 -= 10);
    /// let mut healths = Query::<&Health>::new(&mut world);
    /// assert!(healths.iter(&world).all(|health| health.0 == 90));
    /// # Ok::<(), fresnel_jobs::Error>(())
    /// ```
    pub fn par_for_each_mut<'w>(
        &mut self,
        world: &'w mut World,
        jobs: &JobSystem,
        batch_len: usize,
        body: impl Fn(QueryItem<'w, Q>) + Sync,
    ) {
        self.update(world);
        let tables = ExclusiveTables::new(world.archetypes_mut().as_mut_slice());
        for_each_parallel::<Q, _, _>(jobs, tables, &self.matched, batch_len, &body);
    }

    /// Adds the archetypes created since the last update that this query visits.
    fn update(&mut self, world: &World) {
        assert!(
            self.world == world.id(),
            "query {} is used with another world than the one it was created for",
            any::type_name::<Self>()
        );
        let archetypes = world.archetypes();
        for (archetype, contents) in archetypes.created_since(self.examined) {
            if F::matches(self.filter, contents)
                && let Some(plan) = Q::plan(self.data, contents)
            {
                self.matched.push(Matched { archetype, plan });
            }
        }
        self.examined = archetypes.len();
    }
}

/// Panics if `Q`, whose components are `data`, names a component twice: it would hand out two references to
/// the same value, one of them mutable, or two mutable ones.
fn reject_aliasing<Q: QueryData>(data: Q::Ids, components: &Components) {
    let mut accessed = Vec::new();
    Q::accessed(data, &mut accessed);
    if let Some(duplicate) = sort_finding_duplicate(&mut accessed) {
        panic!(
            "query {} names component {} twice: a component is read or written at most once per query",
            any::type_name::<Q>(),
            components.info(duplicate).name()
        );
    }
}
