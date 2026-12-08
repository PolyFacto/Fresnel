//! Systems: functions whose parameters say what they read and write, so that the scheduler can run them in
//! parallel.

mod param;

use std::marker::PhantomData;

use fresnel_jobs::JobSystem;

use crate::access::{Conflict, SystemAccess};
use crate::resource::ResourceId;
use crate::world::World;

pub use param::{Res, ResMut, SystemParam, SystemParamItem};

use param::sealed::Param;

/// A function the [`Schedule`](crate::Schedule) can run as a system: a function or closure whose parameters
/// are all [`SystemParam`]s (up to 8), returning nothing.
///
/// ```
/// use fresnel_ecs::{Commands, Component, Entity, Query, Res, Resource};
///
/// struct Lifetime { remaining_secs: f32 }
/// impl Component for Lifetime {}
/// struct SimTime { dt_secs: f32 }
/// impl Resource for SimTime {}
///
/// fn expire(mut lifetimes: Query<(Entity, &mut Lifetime)>, time: Res<SimTime>, mut commands: Commands) {
///     for (entity, lifetime) in lifetimes.iter_mut() {
///         lifetime.remaining_secs -= time.dt_secs;
///         if lifetime.remaining_secs <= 0.0 {
///             commands.despawn(entity);
///         }
///     }
/// }
/// ```
///
/// `Marker` distinguishes the implementations for each number of parameters; it is inferred.
pub trait SystemFunction<Marker>: Send + 'static {
    /// The function's parameters, as a tuple.
    type Params: SystemParam;

    /// Calls the function with `params`.
    fn call(&mut self, params: SystemParamItem<'_, Self::Params>);
}

/// Implements [`SystemFunction`] for functions taking parameters named by type parameter and binding.
///
/// A function such as `fn movement(query: Query<'_, ..>)` takes a parameter borrowing the world for any
/// lifetime. The two bounds tie the parameter types named by the function (with some lifetime, from which
/// `Params` is built) to the items the parameters give for every lifetime, which is what a run passes.
macro_rules! impl_system_function {
    ($(($param:ident, $value:ident)),*) => {
        impl<Function, $($param: SystemParam),*> SystemFunction<fn($($param,)*)> for Function
        where
            Function: Send + 'static,
            for<'a> &'a mut Function: FnMut($($param),*) + FnMut($(SystemParamItem<'_, $param>),*),
        {
            type Params = ($($param,)*);

            fn call(&mut self, params: SystemParamItem<'_, Self::Params>) {
                /// Calls `function`: a separate function, so that the compiler picks the bound that takes the
                /// items.
                #[allow(clippy::too_many_arguments, reason = "one argument per system parameter, up to 8")]
                fn call_inner<$($param),*>(mut function: impl FnMut($($param),*), $($value: $param),*) {
                    function($($value),*);
                }
                let ($($value,)*) = params;
                call_inner(self, $($value),*);
            }
        }
    };
}

impl_system_function!();
impl_system_function!((A, a));
impl_system_function!((A, a), (B, b));
impl_system_function!((A, a), (B, b), (C, c));
impl_system_function!((A, a), (B, b), (C, c), (D, d));
impl_system_function!((A, a), (B, b), (C, c), (D, d), (E, e));
impl_system_function!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f));
impl_system_function!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f), (G, g));
impl_system_function!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h)
);

/// A system as the schedule runs it, whatever its parameters.
pub(crate) trait System: Send {
    /// The name given when the system was added: its profiling zone, and how errors refer to it.
    fn name(&self) -> &'static str;

    /// What the system reads and writes.
    fn access(&self) -> &SystemAccess;

    /// A resource the system needs that `world` does not hold, if any.
    fn missing_resource(&self, world: &World) -> Option<ResourceId>;

    /// Runs the system once.
    ///
    /// # Safety
    ///
    /// While it runs, no reference to what the system writes may exist outside it, and no mutable reference to
    /// what it reads, as [`System::access`] reports them. `world` is the world the system was created for.
    unsafe fn run(&mut self, world: &World, jobs: &JobSystem);

    /// Applies what the system deferred during its last run (its commands).
    fn apply(&mut self, world: &mut World);
}

/// A [`SystemFunction`] and the state of its parameters.
pub(crate) struct FunctionSystem<Marker, Function: SystemFunction<Marker>> {
    name: &'static str,
    function: Function,
    state: <Function::Params as Param>::State,
    access: SystemAccess,
    marker: PhantomData<fn() -> Marker>,
}

impl<Marker, Function: SystemFunction<Marker>> FunctionSystem<Marker, Function> {
    /// The system running `function` on `world`, named `name`.
    ///
    /// # Panics
    ///
    /// If two parameters of `function` conflict (one writes what the other reads or writes), or one names a
    /// component twice.
    pub(crate) fn new(name: &'static str, function: Function, world: &mut World) -> Self {
        let state = Function::Params::init(world);
        let mut accesses = Vec::new();
        Function::Params::access(&state, &mut accesses);
        Self {
            name,
            function,
            state,
            access: merge_parameters(name, &accesses, world),
            marker: PhantomData,
        }
    }
}

impl<Marker: 'static, Function: SystemFunction<Marker>> System
    for FunctionSystem<Marker, Function>
{
    fn name(&self) -> &'static str {
        self.name
    }

    fn access(&self) -> &SystemAccess {
        &self.access
    }

    fn missing_resource(&self, world: &World) -> Option<ResourceId> {
        Function::Params::missing_resource(&self.state, world)
    }

    unsafe fn run(&mut self, world: &World, jobs: &JobSystem) {
        // SAFETY: forwarded to the caller: the parameters reach only what they report in `access`.
        let params = unsafe { Function::Params::get(&mut self.state, world, jobs) };
        self.function.call(params);
    }

    fn apply(&mut self, world: &mut World) {
        Function::Params::apply(&mut self.state, world);
    }
}

/// The access of a system whose parameters have `accesses`.
///
/// # Panics
///
/// If two parameters conflict: they would hand out two references to the same value, one of them mutable.
fn merge_parameters(system: &str, accesses: &[SystemAccess], world: &World) -> SystemAccess {
    let mut merged = SystemAccess::default();
    for access in accesses {
        if let Some(conflict) = merged.conflict_with(access) {
            panic!(
                "system {system} has two parameters that use {} while one of them writes it",
                conflict_name(conflict, world)
            );
        }
        merged.extend(access);
    }
    merged
}

/// The type name of what `conflict` is about, for diagnostics.
fn conflict_name(conflict: Conflict, world: &World) -> &'static str {
    match conflict {
        Conflict::Component(id) => world.components().info(id).name(),
        Conflict::Resource(id) => world.resources().name(id),
    }
}
