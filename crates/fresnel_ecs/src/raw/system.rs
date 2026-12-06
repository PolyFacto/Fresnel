//! Systems: the functions a schedule runs on a world, and what they read and write.

use std::any::type_name;
use std::marker::PhantomData;
use std::sync::Mutex;

use fresnel_jobs::JobSystem;

use crate::raw::access::Access;
use crate::raw::param::ParamItem;
use crate::raw::param::sealed::SystemParam;
use crate::world::World;

/// A function that a [`Schedule`](crate::Schedule) can run as a system.
///
/// Two kinds of functions are systems:
///
/// - a function whose parameters are [`Query`](crate::Query), [`Res`](crate::Res) and
///   [`ResMut`](crate::ResMut), from 1 to 8 of them. Its parameters declare what it reads and writes,
///   and it runs in parallel with the systems it does not conflict with;
/// - an exclusive system, a function that takes `&mut World`. It runs alone, and may spawn and
///   despawn entities, add and remove components, and insert and remove resources.
///
/// A system is named after what it does, starting with a verb (see `rust.md`).
///
/// ```
/// use fresnel_ecs::{Component, Query, Schedule, World};
///
/// struct Position(f32);
/// impl Component for Position {}
///
/// fn move_right(mut query: Query<&mut Position>) {
///     for position in &mut query {
///         position.0 += 1.0;
///     }
/// }
///
/// fn spawn_one(world: &mut World) {
///     world.spawn(Position(0.0));
/// }
///
/// let mut schedule = Schedule::new();
/// schedule.add_system(move_right).add_system(spawn_one);
/// ```
pub trait IntoSystem<Marker>: sealed::IntoSystemImpl<Marker> {}

impl<Marker, S: sealed::IntoSystemImpl<Marker>> IntoSystem<Marker> for S {}

pub(crate) mod sealed {
    use super::System;

    /// What an [`IntoSystem`](super::IntoSystem) does, out of reach of other crates so that they
    /// cannot implement it.
    ///
    /// `Marker` tells the kinds of systems apart, so that their implementations do not overlap.
    pub trait IntoSystemImpl<Marker> {
        /// Makes the system.
        ///
        /// # Panics
        ///
        /// Panics if two parameters of the system conflict: one of them writes what the other
        /// reads or writes.
        fn into_system(self) -> System;
    }

    /// Marks the exclusive systems, which take `&mut World`.
    pub struct Exclusive;
}

/// A system of a schedule: its name and how it runs.
///
/// `pub` only so that the sealed traits of the crate can name it: the module is private.
pub struct System {
    /// The name of the system: the path of its function.
    pub(crate) name: &'static str,
    pub(crate) kind: SystemKind,
}

/// How a system runs.
pub(crate) enum SystemKind {
    /// A system that runs in parallel with the systems it does not conflict with.
    ///
    /// The mutex is locked once per run, by the job that runs the system.
    Parallel {
        access: Access,
        function: Mutex<Box<dyn ParallelSystem>>,
    },
    /// A system that runs alone, on an exclusive borrow of the world.
    ///
    /// The mutex is never locked: it only makes the system shareable between threads, as the
    /// parallel systems next to it are.
    Exclusive(Mutex<ExclusiveFunction>),
}

/// The function of an exclusive system.
pub(crate) type ExclusiveFunction = Box<dyn FnMut(&mut World) + Send>;

/// A system that runs in parallel with the systems it does not conflict with.
pub(crate) trait ParallelSystem: Send {
    /// Runs the system on `world`, from a job of `jobs`.
    ///
    /// # Safety
    ///
    /// While it runs, `world` is not changed by another path, and no other system borrows what
    /// this one reads or writes in a way that conflicts with its access.
    unsafe fn run(&mut self, world: &World, jobs: &JobSystem, name: &'static str);
}

/// A function run as a parallel system, with the parameters `Marker` names.
struct FunctionSystem<F, Marker> {
    function: F,
    marker: PhantomData<fn() -> Marker>,
}

/// Implements the systems for the functions of the given parameters, each named by a type and a
/// binding.
macro_rules! impl_function_system {
    ($($param:ident $value:ident),+) => {
        impl<F, $($param: SystemParam + 'static),+> sealed::IntoSystemImpl<fn($($param,)+)> for F
        where
            F: Send + 'static,
            for<'a> &'a mut F: FnMut($($param),+) + FnMut($(ParamItem<'_, $param>),+),
        {
            fn into_system(self) -> System {
                let name = type_name::<F>();
                let mut access = Access::new(name);
                $($param::access(&mut access);)+
                let function = FunctionSystem::<F, fn($($param,)+)> {
                    function: self,
                    marker: PhantomData,
                };
                System {
                    name,
                    kind: SystemKind::Parallel {
                        access,
                        function: Mutex::new(Box::new(function)),
                    },
                }
            }
        }

        impl<F, $($param: SystemParam + 'static),+> ParallelSystem
            for FunctionSystem<F, fn($($param,)+)>
        where
            F: Send + 'static,
            for<'a> &'a mut F: FnMut($($param),+) + FnMut($(ParamItem<'_, $param>),+),
        {
            unsafe fn run(&mut self, world: &World, jobs: &JobSystem, name: &'static str) {
                // Calling through a generic function lets the compiler pick the lifetimes of the
                // parameters.
                fn call<$($param),+>(
                    mut function: impl FnMut($($param),+),
                    ($($value,)+): ($($param,)+),
                ) {
                    function($($value),+);
                }
                $(
                    // SAFETY: the caller guarantees that no other system borrows what this one
                    // reads or writes in a way that conflicts with its access, and the parameters
                    // of the system do not conflict with each other, checked by `Access` when the
                    // system was made.
                    let $value = unsafe { $param::fetch(world, jobs, name) };
                )+
                call(&mut self.function, ($($value,)+));
            }
        }
    };
}

impl_function_system!(A a);
impl_function_system!(A a, B b);
impl_function_system!(A a, B b, C c);
impl_function_system!(A a, B b, C c, D d);
impl_function_system!(A a, B b, C c, D d, E e);
impl_function_system!(A a, B b, C c, D d, E e, G g);
impl_function_system!(A a, B b, C c, D d, E e, G g, H h);
impl_function_system!(A a, B b, C c, D d, E e, G g, H h, I i);

impl<F> sealed::IntoSystemImpl<sealed::Exclusive> for F
where
    F: FnMut(&mut World) + Send + 'static,
{
    fn into_system(self) -> System {
        System {
            name: type_name::<F>(),
            kind: SystemKind::Exclusive(Mutex::new(Box::new(self))),
        }
    }
}
