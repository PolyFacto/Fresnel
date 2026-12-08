//! System parameters: what a system asks for, from which the scheduler knows what it reads and writes.

use std::ops::{Deref, DerefMut};

use fresnel_jobs::JobSystem;

use crate::access::SystemAccess;
use crate::command::{CommandQueue, Commands};
use crate::query::{Query, QueryData, QueryFilter, QueryState};
use crate::resource::{Resource, ResourceId};
use crate::world::World;

use sealed::Param;

/// Why a resource is present when a system gets it: the schedule checks every system's resources before
/// running a stage, and nothing removes resources while the stage runs.
const CHECKED: &str = "the schedule checks a stage's resources before running it";

/// A parameter of a system function: what the system asks for, and therefore what it reads and writes.
///
/// | Parameter | Gives | Reads | Writes |
/// |---|---|---|---|
/// | [`Query<Q, F>`](Query) | Iteration over entities | Components `Q` reads | Components `Q` writes |
/// | [`Res<R>`] | The resource `R` | `R` | |
/// | [`ResMut<R>`] | The resource `R`, mutably | | `R` |
/// | [`Commands`] | Changes applied at the end of the stage | | |
/// | `&JobSystem` | The job system, for parallel loops | | |
///
/// The [`Schedule`](crate::Schedule) runs two systems at the same time only if neither writes what the other
/// reads or writes. Within one system, two parameters may not conflict either: `(Query<&mut Health>,
/// Query<&Health>)` would hand out two references to the same values, and is rejected when the system is added.
///
/// Implemented by the engine only (sealed).
pub trait SystemParam: Param {}

/// What a parameter of type `P` gives the system, borrowing the world for `'w`.
pub type SystemParamItem<'w, P> = <P as Param>::Item<'w>;

pub(crate) mod sealed {
    use fresnel_jobs::JobSystem;

    use crate::access::SystemAccess;
    use crate::resource::ResourceId;
    use crate::world::World;

    /// The operations of [`SystemParam`](super::SystemParam), hidden from its users.
    pub trait Param {
        /// What the parameter keeps between runs of its system.
        type State: Send + 'static;
        /// What the parameter gives the system for one run, borrowing the world for `'w`.
        type Item<'w>;

        /// The parameter's state for a system of `world`, created when the system is added.
        fn init(world: &mut World) -> Self::State;

        /// Appends what each parameter reads and writes: one entry per parameter, so that the conflicts
        /// between the parameters of one system can be found.
        fn access(state: &Self::State, accesses: &mut Vec<SystemAccess>);

        /// A resource the parameter needs that `world` does not hold, if any.
        fn missing_resource(_state: &Self::State, _world: &World) -> Option<ResourceId> {
            None
        }

        /// What the parameter gives the system for one run.
        ///
        /// # Safety
        ///
        /// While the item is alive (`'w`), no reference to what the parameter writes may exist besides those it
        /// hands out, and no mutable reference to what it reads, as [`Param::access`] reports them. `world` is
        /// the world the state was created for.
        unsafe fn get<'w>(
            state: &'w mut Self::State,
            world: &'w World,
            jobs: &'w JobSystem,
        ) -> Self::Item<'w>;

        /// Applies what the parameter deferred during the run, once the systems of the stage are done.
        fn apply(_state: &mut Self::State, _world: &mut World) {}
    }
}

impl<Q: QueryData + 'static, F: QueryFilter + 'static> Param for Query<'_, Q, F> {
    type State = QueryState<Q, F>;
    type Item<'w> = Query<'w, Q, F>;

    fn init(world: &mut World) -> Self::State {
        QueryState::new(world)
    }

    fn access(state: &Self::State, accesses: &mut Vec<SystemAccess>) {
        accesses.push(SystemAccess {
            components: state.access(),
            ..SystemAccess::default()
        });
    }

    unsafe fn get<'w>(
        state: &'w mut Self::State,
        world: &'w World,
        _: &'w JobSystem,
    ) -> Self::Item<'w> {
        state.update(world);
        // SAFETY: forwarded to the caller, for the components the query reads and writes.
        unsafe { Query::new(world, state) }
    }
}

impl<Q: QueryData + 'static, F: QueryFilter + 'static> SystemParam for Query<'_, Q, F> {}

/// A system parameter: the resource `R`, read.
///
/// The [stage](crate::Schedule::run) fails with [`Error::MissingResource`](crate::Error::MissingResource)
/// if the world does not hold one.
pub struct Res<'w, R: Resource> {
    value: &'w R,
}

impl<R: Resource> Deref for Res<'_, R> {
    type Target = R;

    fn deref(&self) -> &R {
        self.value
    }
}

/// Registers `R` in `world`, and returns its id.
fn register<R: Resource>(world: &mut World) -> ResourceId {
    world.resources_mut().register::<R>()
}

/// Appends the access of a parameter that reads (`is_written` false) or writes the resource `id`.
fn push_resource_access(id: ResourceId, is_written: bool, accesses: &mut Vec<SystemAccess>) {
    let mut access = SystemAccess::default();
    if is_written {
        access.resources.add_write(id);
    } else {
        access.resources.add_read(id);
    }
    accesses.push(access);
}

/// `id` if `world` does not hold the resource `id`.
fn missing(id: ResourceId, world: &World) -> Option<ResourceId> {
    (!world.resources().contains(id)).then_some(id)
}

impl<R: Resource> Param for Res<'_, R> {
    type State = ResourceId;
    type Item<'w> = Res<'w, R>;

    fn init(world: &mut World) -> Self::State {
        register::<R>(world)
    }

    fn access(state: &Self::State, accesses: &mut Vec<SystemAccess>) {
        push_resource_access(*state, false, accesses);
    }

    fn missing_resource(state: &Self::State, world: &World) -> Option<ResourceId> {
        missing(*state, world)
    }

    unsafe fn get<'w>(
        state: &'w mut Self::State,
        world: &'w World,
        _: &'w JobSystem,
    ) -> Self::Item<'w> {
        Res {
            value: world.resources().get_by_id(*state).expect(CHECKED),
        }
    }
}

impl<R: Resource> SystemParam for Res<'_, R> {}

/// A system parameter: the resource `R`, read and written.
///
/// The [stage](crate::Schedule::run) fails with [`Error::MissingResource`](crate::Error::MissingResource)
/// if the world does not hold one.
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

impl<R: Resource> Param for ResMut<'_, R> {
    type State = ResourceId;
    type Item<'w> = ResMut<'w, R>;

    fn init(world: &mut World) -> Self::State {
        register::<R>(world)
    }

    fn access(state: &Self::State, accesses: &mut Vec<SystemAccess>) {
        push_resource_access(*state, true, accesses);
    }

    fn missing_resource(state: &Self::State, world: &World) -> Option<ResourceId> {
        missing(*state, world)
    }

    unsafe fn get<'w>(
        state: &'w mut Self::State,
        world: &'w World,
        _: &'w JobSystem,
    ) -> Self::Item<'w> {
        // SAFETY: forwarded to the caller: the parameter writes this resource, so no other reference to it
        // exists while the item lives.
        let value = unsafe { world.resources().get_unchecked_mut(*state) };
        ResMut {
            value: value.expect(CHECKED),
        }
    }
}

impl<R: Resource> SystemParam for ResMut<'_, R> {}

impl Param for Commands<'_> {
    type State = CommandQueue;
    type Item<'w> = Commands<'w>;

    fn init(_: &mut World) -> Self::State {
        CommandQueue::default()
    }

    fn access(_: &Self::State, accesses: &mut Vec<SystemAccess>) {
        // Commands only touch the world once the stage is done: they read and write nothing while systems run.
        accesses.push(SystemAccess::default());
    }

    unsafe fn get<'w>(
        state: &'w mut Self::State,
        _: &'w World,
        _: &'w JobSystem,
    ) -> Self::Item<'w> {
        Commands::new(state)
    }

    fn apply(state: &mut Self::State, world: &mut World) {
        state.apply(world);
    }
}

impl SystemParam for Commands<'_> {}

impl Param for &JobSystem {
    type State = ();
    type Item<'w> = &'w JobSystem;

    fn init(_: &mut World) -> Self::State {}

    fn access((): &Self::State, accesses: &mut Vec<SystemAccess>) {
        accesses.push(SystemAccess::default());
    }

    unsafe fn get<'w>(_: &'w mut Self::State, _: &'w World, jobs: &'w JobSystem) -> Self::Item<'w> {
        jobs
    }
}

impl SystemParam for &JobSystem {}

/// Implements [`SystemParam`] for a tuple of parameters, named by type parameter and binding.
macro_rules! impl_system_param {
    ($(($param:ident, $value:ident)),*) => {
        #[allow(
            unused_unsafe,
            clippy::unused_unit,
            reason = "the empty tuple has no parameter: its state and items are `()`"
        )]
        impl<$($param: Param),*> Param for ($($param,)*) {
            type State = ($($param::State,)*);
            type Item<'w> = ($($param::Item<'w>,)*);

            fn init(_world: &mut World) -> Self::State {
                ($($param::init(_world),)*)
            }

            fn access(state: &Self::State, _accesses: &mut Vec<SystemAccess>) {
                let ($($value,)*) = state;
                $($param::access($value, _accesses);)*
            }

            fn missing_resource(state: &Self::State, _world: &World) -> Option<ResourceId> {
                let ($($value,)*) = state;
                None$(.or_else(|| $param::missing_resource($value, _world)))*
            }

            unsafe fn get<'w>(
                state: &'w mut Self::State,
                _world: &'w World,
                _jobs: &'w JobSystem,
            ) -> Self::Item<'w> {
                let ($($value,)*) = state;
                // SAFETY: forwarded to the caller, for each parameter.
                unsafe { ($($param::get($value, _world, _jobs),)*) }
            }

            fn apply(state: &mut Self::State, _world: &mut World) {
                let ($($value,)*) = state;
                $($param::apply($value, _world);)*
            }
        }

        impl<$($param: SystemParam),*> SystemParam for ($($param,)*) {}
    };
}

impl_system_param!();
impl_system_param!((A, a));
impl_system_param!((A, a), (B, b));
impl_system_param!((A, a), (B, b), (C, c));
impl_system_param!((A, a), (B, b), (C, c), (D, d));
impl_system_param!((A, a), (B, b), (C, c), (D, d), (E, e));
impl_system_param!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f));
impl_system_param!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f), (G, g));
impl_system_param!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h)
);
