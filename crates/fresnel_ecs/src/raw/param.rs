//! System parameters: what a system declares it reads and writes, and receives when it runs.

use std::any::{Any, type_name};
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};

use fresnel_jobs::JobSystem;

use crate::archetype::Archetype;
use crate::component::Components;
use crate::raw::access::Access;
use crate::raw::query::{QueryData, QueryIter};
use crate::resource::Resource;
use crate::world::World;

pub(crate) mod sealed {
    use super::{Access, JobSystem, World};

    /// A parameter of a system, out of reach of other crates so that they cannot implement it.
    pub trait SystemParam {
        /// The parameter, borrowing the world for `'w`.
        type Item<'w>;

        /// Adds what the parameter reads and writes to `access`.
        ///
        /// # Panics
        ///
        /// Panics if `access` already reads what the parameter writes, or already writes what the
        /// parameter reads or writes.
        fn access(access: &mut Access);

        /// Borrows the parameter from `world`, for the system named `system`, which the schedule
        /// runs on `jobs`.
        ///
        /// # Safety
        ///
        /// For `'w`, `world` is not changed by another path, no other reference to what the
        /// parameter writes exists, and no mutable reference to what it reads exists.
        ///
        /// # Panics
        ///
        /// Panics if `world` does not hold a resource the parameter needs.
        unsafe fn fetch<'w>(
            world: &'w World,
            jobs: &'w JobSystem,
            system: &'static str,
        ) -> Self::Item<'w>;
    }
}

use sealed::SystemParam;

/// The parameter `P`, borrowing the world for `'w`.
pub(crate) type ParamItem<'w, P> = <P as SystemParam>::Item<'w>;

/// A system parameter that iterates over the entities that have every component of the query
/// `Q` (see [`QueryData`]).
///
/// The system reads the components `Q` reads, and writes the components `Q` writes.
///
/// ```
/// use fresnel_ecs::{Component, Query};
///
/// struct Position(f32);
/// impl Component for Position {}
///
/// struct Velocity(f32);
/// impl Component for Velocity {}
///
/// fn apply_velocity(mut query: Query<(&mut Position, &Velocity)>) {
///     for (position, velocity) in &mut query {
///         position.0 += velocity.0;
///     }
/// }
/// ```
pub struct Query<'w, Q: QueryData> {
    archetypes: &'w [Archetype],
    components: &'w Components,
    marker: PhantomData<Q>,
}

impl<Q: QueryData> Query<'_, Q> {
    /// Iterates over the entities that have every component of `Q`, giving what `Q` reads and
    /// writes for each of them.
    ///
    /// The entities are visited archetype by archetype, each archetype in a linear pass over its
    /// arrays. Their order is not specified.
    pub fn iter_mut(&mut self) -> QueryIter<'_, Q> {
        // SAFETY: a `Query` is only made by `fetch`, whose caller guarantees that no other system
        // borrows the columns of `Q` in a way that conflicts with `Q` while the system runs, and
        // the system's parameters do not conflict with each other (see `Access`). The iterator
        // borrows `self` mutably, so no other iterator of this query lives meanwhile.
        unsafe { QueryIter::new(self.archetypes, self.components) }
    }
}

impl<'a, Q: QueryData> IntoIterator for &'a mut Query<'_, Q> {
    type Item = Q::Item<'a>;
    type IntoIter = QueryIter<'a, Q>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<Q: QueryData> SystemParam for Query<'_, Q> {
    type Item<'w> = Query<'w, Q>;

    fn access(access: &mut Access) {
        Q::access(access);
    }

    unsafe fn fetch<'w>(
        world: &'w World,
        _jobs: &'w JobSystem,
        _system: &'static str,
    ) -> Self::Item<'w> {
        Query {
            archetypes: world.archetypes(),
            components: world.components(),
            marker: PhantomData,
        }
    }
}

/// A system parameter that reads the resource `R`.
///
/// # Panics
///
/// The system panics when it runs if the world does not hold an `R`.
///
/// ```
/// use fresnel_ecs::{Res, Resource};
///
/// struct Gravity(f32);
/// impl Resource for Gravity {}
///
/// fn print_gravity(gravity: Res<Gravity>) {
///     println!("{}", gravity.0);
/// }
/// ```
pub struct Res<'w, R: Resource> {
    value: &'w R,
}

// Written by hand: a derive would require `R: Clone`. Being `Copy` also lets systems take a `Res`
// by value without tripping `clippy::needless_pass_by_value`.
impl<R: Resource> Clone for Res<'_, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R: Resource> Copy for Res<'_, R> {}

impl<R: Resource> Deref for Res<'_, R> {
    type Target = R;

    fn deref(&self) -> &R {
        self.value
    }
}

impl<R: Resource> SystemParam for Res<'_, R> {
    type Item<'w> = Res<'w, R>;

    fn access(access: &mut Access) {
        access.read_resource::<R>();
    }

    unsafe fn fetch<'w>(
        world: &'w World,
        _jobs: &'w JobSystem,
        system: &'static str,
    ) -> Self::Item<'w> {
        let value: &dyn Any = &**world
            .resources()
            .cell::<R>()
            .unwrap_or_else(|| missing_resource::<R>(system))
            .get();
        Res {
            value: value
                .downcast_ref()
                .expect("each resource is stored under its own type identifier"),
        }
    }
}

/// A system parameter that writes the resource `R`.
///
/// # Panics
///
/// The system panics when it runs if the world does not hold an `R`.
///
/// ```
/// use fresnel_ecs::{ResMut, Resource};
///
/// struct Score(u32);
/// impl Resource for Score {}
///
/// fn add_point(mut score: ResMut<Score>) {
///     score.0 += 1;
/// }
/// ```
pub struct ResMut<'w, R: Resource> {
    value: &'w mut R,
}

impl<R: Resource> Deref for ResMut<'_, R> {
    type Target = R;

    fn deref(&self) -> &R {
        self.value
    }
}

impl<R: Resource> DerefMut for ResMut<'_, R> {
    fn deref_mut(&mut self) -> &mut R {
        self.value
    }
}

impl<R: Resource> SystemParam for ResMut<'_, R> {
    type Item<'w> = ResMut<'w, R>;

    fn access(access: &mut Access) {
        access.write_resource::<R>();
    }

    unsafe fn fetch<'w>(
        world: &'w World,
        _jobs: &'w JobSystem,
        system: &'static str,
    ) -> Self::Item<'w> {
        let cell = world
            .resources()
            .cell::<R>()
            .unwrap_or_else(|| missing_resource::<R>(system));
        // SAFETY: the caller guarantees that no other reference to the resource, which the
        // parameter writes, exists for `'w`.
        let value: &mut dyn Any = &mut **unsafe { cell.borrow_mut() };
        ResMut {
            value: value
                .downcast_mut()
                .expect("each resource is stored under its own type identifier"),
        }
    }
}

/// A system parameter that gives the job system the schedule runs the system on, so that the
/// system spreads its own work over the workers.
///
/// It reads and writes nothing of the world: it never conflicts with another parameter or
/// system. The system opens a scope on it as on any job system: the thread that waits for the
/// scope runs other jobs meanwhile, the systems that run at the same time included.
///
/// ```
/// use fresnel_ecs::{Component, Jobs, Query};
///
/// struct Speck(f32);
/// impl Component for Speck {}
///
/// fn age_specks(mut specks: Query<&mut Speck>, jobs: Jobs) {
///     jobs.scope(|s| {
///         for speck in &mut specks {
///             s.spawn(move || speck.0 += 1.0);
///         }
///     });
/// }
/// ```
#[derive(Clone, Copy)]
pub struct Jobs<'w> {
    jobs: &'w JobSystem,
}

impl Deref for Jobs<'_> {
    type Target = JobSystem;

    fn deref(&self) -> &JobSystem {
        self.jobs
    }
}

impl SystemParam for Jobs<'_> {
    type Item<'w> = Jobs<'w>;

    fn access(_access: &mut Access) {}

    unsafe fn fetch<'w>(
        _world: &'w World,
        jobs: &'w JobSystem,
        _system: &'static str,
    ) -> Self::Item<'w> {
        Jobs { jobs }
    }
}

/// Panics because the system `system` needs the resource `R`, which the world does not hold.
fn missing_resource<R: Resource>(system: &str) -> ! {
    panic!(
        "the system `{system}` needs the resource `{}`, which the world does not hold",
        type_name::<R>()
    )
}
