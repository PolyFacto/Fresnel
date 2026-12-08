//! Queries: typed iteration over the entities that have a given set of components.

mod data;
mod filter;
mod rows;

use std::any;

use fresnel_jobs::JobSystem;

use crate::access::Access;
use crate::component::{ComponentId, sort_finding_duplicate};
use crate::world::{World, WorldId};

pub use data::{QueryData, QueryItem, ReadOnlyQueryData};
pub use filter::{QueryFilter, With, Without};

use rows::{Matched, for_each_parallel, map_parallel, row_count, rows};

/// Iterates over the entities of a [`World`] that have the components `Q` names and pass the filter `F`,
/// yielding what `Q` asks for (see [`QueryData`] and [`QueryFilter`]).
///
/// A query state is created once for a world and reused every frame: it remembers which archetypes match, and
/// only examines the archetypes created since its last use. Systems do not create one: they take a [`Query`]
/// parameter, whose state the [`Schedule`](crate::Schedule) keeps. A query state serves code that holds the
/// world itself.
///
/// ```
/// use fresnel_ecs::{Component, Entity, QueryState, Without, World};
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
/// let mut movers = QueryState::<(&mut Position, &Velocity), Without<Frozen>>::new(&mut world);
/// for (position, velocity) in movers.iter_mut(&mut world) {
///     position.x_m += velocity.x_m_per_s;
/// }
///
/// let mut positions = QueryState::<(Entity, &Position)>::new(&mut world);
/// for (entity, position) in positions.iter(&world) {
///     let expected = if entity == moving { 2.0 } else { 0.0 };
///     assert_eq!(position.x_m, expected);
/// }
/// ```
///
/// Rows are visited archetype by archetype, in an order that changes when entities are spawned, despawned or
/// moved: code whose result depends on the order sorts by [`Entity`](crate::Entity) first.
pub struct QueryState<Q: QueryData, F: QueryFilter = ()> {
    world: WorldId,
    data: Q::Ids,
    filter: F::Ids,
    /// How many of the world's archetypes were examined: the next update only examines the newer ones.
    examined: usize,
    /// The archetypes this query visits, in increasing id order.
    matched: Vec<Matched<Q::Plan>>,
}

impl<Q: QueryData, F: QueryFilter> QueryState<Q, F> {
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
        let query = Self {
            world: world.id(),
            data,
            filter,
            examined: 0,
            matched: Vec::new(),
        };
        query.reject_aliasing(world);
        query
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
        // SAFETY: `Q` only reads, and `world` stays borrowed while the items live: no mutable reference to its
        // columns exists meanwhile.
        unsafe { self.rows(world) }
    }

    /// The items of the entities this query visits, with mutable access to the components it writes.
    ///
    /// # Panics
    ///
    /// If `world` is not the world this query was created for.
    pub fn iter_mut<'w>(&mut self, world: &'w mut World) -> impl Iterator<Item = QueryItem<'w, Q>> {
        self.update(world);
        // SAFETY: `world` is borrowed exclusively while the items live, so they are the only references to its
        // columns.
        unsafe { self.rows(world) }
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
        // SAFETY: as in `iter`.
        unsafe { self.for_each_parallel(world, jobs, batch_len, &body) };
    }

    /// Like [`QueryState::par_for_each`], with mutable access to the components the query writes.
    ///
    /// # Panics
    ///
    /// If `world` is not the world this query was created for. If `body` panics, the panic is resumed here once
    /// every batch has finished or stopped.
    ///
    /// ```
    /// # struct Health(u32); impl fresnel_ecs::Component for Health {}
    /// use fresnel_ecs::{QueryState, World};
    /// use fresnel_jobs::JobSystem;
    ///
    /// let jobs = JobSystem::new()?;
    /// let mut world = World::new();
    /// for _ in 0..1_000 {
    ///     world.spawn((Health(100),));
    /// }
    /// let mut damage = QueryState::<&mut Health>::new(&mut world);
    /// damage.par_for_each_mut(&mut world, &jobs, 256, |health| health.0 -= 10);
    /// let mut healths = QueryState::<&Health>::new(&mut world);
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
        // SAFETY: as in `iter_mut`.
        unsafe { self.for_each_parallel(world, jobs, batch_len, &body) };
    }

    /// Sets `out` to one value per entity this query visits: `map` of its item, computed in parallel on `jobs`.
    /// `out[i]` is the value of the `i`-th item [`QueryState::iter`] yields.
    ///
    /// Rows are cut into batches as in [`QueryState::par_for_each`], each writing its own slots of `out`: the
    /// result does not depend on which thread computes it. `out` is resized to the number of entities, then
    /// every slot is overwritten in place: nothing is allocated once `out` has held as many values. The way to
    /// gather a component into a contiguous buffer, for code that wants a slice (a spatial grid, a GPU buffer).
    ///
    /// # Panics
    ///
    /// If `world` is not the world this query was created for. If `map` panics, the panic is resumed here once
    /// every batch has finished or stopped.
    ///
    /// ```
    /// # struct Health(u32); impl fresnel_ecs::Component for Health {}
    /// use fresnel_ecs::{QueryState, World};
    /// use fresnel_jobs::JobSystem;
    ///
    /// let jobs = JobSystem::new()?;
    /// let mut world = World::new();
    /// for health in 0..1_000 {
    ///     world.spawn((Health(health),));
    /// }
    /// let mut healths = QueryState::<&Health>::new(&mut world);
    /// let mut doubled = Vec::new();
    /// healths.par_map_into(&world, &jobs, 256, &mut doubled, |health| health.0 * 2);
    /// assert!(healths.iter(&world).zip(&doubled).all(|(health, double)| health.0 * 2 == *double));
    /// # Ok::<(), fresnel_jobs::Error>(())
    /// ```
    pub fn par_map_into<'w, T: Default + Send>(
        &mut self,
        world: &'w World,
        jobs: &JobSystem,
        batch_len: usize,
        out: &mut Vec<T>,
        map: impl Fn(QueryItem<'w, Q>) -> T + Sync,
    ) where
        Q: ReadOnlyQueryData,
    {
        self.update(world);
        // SAFETY: as in `iter`.
        unsafe { self.map_parallel(world, jobs, batch_len, out, &map) };
    }

    /// What the query reads and writes.
    pub(crate) fn access(&self) -> Access<ComponentId> {
        let mut access = Access::default();
        Q::accessed(self.data, &mut access);
        access
    }

    /// Adds the archetypes created since the last update that this query visits.
    ///
    /// # Panics
    ///
    /// If `world` is not the world this query was created for.
    pub(crate) fn update(&mut self, world: &World) {
        assert!(
            self.world == world.id(),
            "query {} is used with another world than the one it was created for",
            any::type_name::<Self>()
        );
        for (archetype, contents) in world.archetypes().created_since(self.examined) {
            if F::matches(self.filter, contents)
                && let Some(plan) = Q::plan(self.data, contents)
            {
                self.matched.push(Matched { archetype, plan });
            }
            // Counted as each archetype is examined, never twice even if an update stops halfway: two entries
            // for one archetype would hand out its rows twice.
            self.examined = archetype.index() + 1;
        }
    }

    /// The items of the entities this query visits, in `world`, which it was last updated with.
    ///
    /// # Safety
    ///
    /// While the items are alive (`'w`), no reference to the columns `Q` writes may exist besides them, and no
    /// mutable reference to the columns it reads.
    unsafe fn rows<'w>(&self, world: &'w World) -> impl Iterator<Item = QueryItem<'w, Q>> {
        // SAFETY: forwarded to the caller; `Q` names each component at most once (checked by `new`).
        unsafe { rows::<Q>(world.archetypes().as_slice(), &self.matched) }
    }

    /// Calls `body` on the item of every entity this query visits, in `world`, which it was last updated with,
    /// in parallel on `jobs`.
    ///
    /// # Safety
    ///
    /// As [`QueryState::rows`].
    unsafe fn for_each_parallel<'w>(
        &self,
        world: &'w World,
        jobs: &JobSystem,
        batch_len: usize,
        body: &(impl Fn(QueryItem<'w, Q>) + Sync),
    ) {
        let archetypes = world.archetypes().as_slice();
        // SAFETY: forwarded to the caller; `Q` names each component at most once (checked by `new`).
        unsafe { for_each_parallel::<Q, _>(jobs, archetypes, &self.matched, batch_len, body) };
    }

    /// Sets `out` to `map` of the item of every entity this query visits, in `world`, which it was last updated
    /// with, in parallel on `jobs`.
    ///
    /// # Safety
    ///
    /// As [`QueryState::rows`].
    unsafe fn map_parallel<'w, T: Default + Send>(
        &self,
        world: &'w World,
        jobs: &JobSystem,
        batch_len: usize,
        out: &mut Vec<T>,
        map: &(impl Fn(QueryItem<'w, Q>) -> T + Sync),
    ) {
        let archetypes = world.archetypes().as_slice();
        out.resize_with(row_count(archetypes, &self.matched), T::default);
        // SAFETY: forwarded to the caller; `Q` names each component at most once (checked by `new`).
        unsafe { map_parallel::<Q, _, _>(jobs, archetypes, &self.matched, batch_len, out, map) };
    }

    /// Panics if `Q` names a component twice: it would hand out two references to the same value, one of them
    /// mutable, or two mutable ones.
    fn reject_aliasing(&self, world: &World) {
        let mut named: Vec<ComponentId> = self.access().named().collect();
        if let Some(duplicate) = sort_finding_duplicate(&mut named) {
            panic!(
                "query {} names component {} twice: a component is read or written at most once per query",
                any::type_name::<Q>(),
                world.components().info(duplicate).name()
            );
        }
    }
}

/// A system's query: iterates over the entities of the system's world that have the components `Q` names and
/// pass the filter `F`, yielding what `Q` asks for (see [`QueryData`] and [`QueryFilter`]).
///
/// A system takes it as a parameter; the [`Schedule`](crate::Schedule) keeps its state between runs, and never
/// runs the system at the same time as another that writes what it reads, or reads what it writes:
///
/// ```
/// use fresnel_ecs::{Component, Query, Res, Resource};
///
/// struct Position { x_m: f32 }
/// impl Component for Position {}
/// struct Velocity { x_m_per_s: f32 }
/// impl Component for Velocity {}
/// struct SimTime { dt_secs: f32 }
/// impl Resource for SimTime {}
///
/// fn movement(mut movers: Query<(&mut Position, &Velocity)>, time: Res<SimTime>) {
///     for (position, velocity) in movers.iter_mut() {
///         position.x_m += velocity.x_m_per_s * time.dt_secs;
///     }
/// }
/// ```
///
/// Rows are visited archetype by archetype, in an order that changes when entities are spawned, despawned or
/// moved: code whose result depends on the order sorts by [`Entity`](crate::Entity) first.
pub struct Query<'w, Q: QueryData, F: QueryFilter = ()> {
    world: &'w World,
    state: &'w QueryState<Q, F>,
}

impl<'w, Q: QueryData, F: QueryFilter> Query<'w, Q, F> {
    /// The query of `state` over `world`, which `state` was last updated with.
    ///
    /// # Safety
    ///
    /// For `'w`, no reference to the columns `Q` writes may exist besides those the query hands out, and no
    /// mutable reference to the columns it reads.
    pub(crate) unsafe fn new(world: &'w World, state: &'w QueryState<Q, F>) -> Self {
        Self { world, state }
    }

    /// The items of the entities this query visits, read only.
    pub fn iter(&self) -> impl Iterator<Item = QueryItem<'_, Q>>
    where
        Q: ReadOnlyQueryData,
    {
        // SAFETY: `Q` only reads, and the contract of `new` excludes mutable references to what it reads.
        unsafe { self.state.rows(self.world) }
    }

    /// The items of the entities this query visits, with mutable access to the components it writes.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = QueryItem<'_, Q>> {
        // SAFETY: the contract of `new` leaves the columns `Q` writes to this query, and `&mut self` makes these
        // items the only ones it hands out while they live.
        unsafe { self.state.rows(self.world) }
    }

    /// Calls `body` on the item of every entity this query visits, in parallel on `jobs`, and returns once
    /// every call is done. See [`QueryState::par_for_each`].
    ///
    /// # Panics
    ///
    /// If `body` panics, the panic is resumed here once every batch has finished or stopped.
    pub fn par_for_each<'s>(
        &'s self,
        jobs: &JobSystem,
        batch_len: usize,
        body: impl Fn(QueryItem<'s, Q>) + Sync,
    ) where
        Q: ReadOnlyQueryData,
    {
        // SAFETY: as in `iter`.
        unsafe {
            self.state
                .for_each_parallel(self.world, jobs, batch_len, &body);
        }
    }

    /// Like [`Query::par_for_each`], with mutable access to the components the query writes.
    ///
    /// # Panics
    ///
    /// If `body` panics, the panic is resumed here once every batch has finished or stopped.
    pub fn par_for_each_mut<'s>(
        &'s mut self,
        jobs: &JobSystem,
        batch_len: usize,
        body: impl Fn(QueryItem<'s, Q>) + Sync,
    ) {
        // SAFETY: as in `iter_mut`.
        unsafe {
            self.state
                .for_each_parallel(self.world, jobs, batch_len, &body);
        }
    }

    /// Sets `out` to one value per entity this query visits: `map` of its item, computed in parallel on `jobs`.
    /// See [`QueryState::par_map_into`].
    ///
    /// # Panics
    ///
    /// If `map` panics, the panic is resumed here once every batch has finished or stopped.
    pub fn par_map_into<'s, T: Default + Send>(
        &'s self,
        jobs: &JobSystem,
        batch_len: usize,
        out: &mut Vec<T>,
        map: impl Fn(QueryItem<'s, Q>) -> T + Sync,
    ) where
        Q: ReadOnlyQueryData,
    {
        // SAFETY: as in `iter`.
        unsafe {
            self.state
                .map_parallel(self.world, jobs, batch_len, out, &map);
        }
    }
}
