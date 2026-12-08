//! Resources: values of which a world holds at most one per type, outside any entity (simulation time, random
//! number streams, settings).

use std::any::{self, Any, TypeId};
use std::collections::HashMap;

use crate::cell::SharedCell;
use crate::index::to_u32;

/// Why a resource downcast cannot fail: a slot only ever holds values of the type it was registered for.
const SLOT_TYPE_INVARIANT: &str = "a resource slot only holds the type it was registered for";

/// A value a [`World`](crate::World) holds at most one of, outside any entity: simulation time, random number
/// streams, settings.
///
/// A type opts in explicitly, as components do:
///
/// ```
/// struct SimTime {
///     dt_secs: f32,
/// }
///
/// impl fresnel_ecs::Resource for SimTime {}
///
/// let mut world = fresnel_ecs::World::new();
/// world.insert_resource(SimTime { dt_secs: 1.0 / 60.0 });
/// assert!(world.resource::<SimTime>().is_some());
/// ```
///
/// Resources are `Send + Sync` so that systems can run on several threads, and `'static` since the world owns
/// them.
pub trait Resource: Send + Sync + 'static {}

/// Index of a resource type in its world's registry.
///
/// `pub` only because system parameters reach it through their sealed traits: its module is private, so it
/// cannot be named outside the crate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceId(u32);

/// A resource type and its value, if the world holds one.
struct Slot {
    name: &'static str,
    value: SharedCell<Option<Box<dyn Any + Send + Sync>>>,
}

/// The resources of a world. A type gets a slot on first use, which then holds its value or nothing.
#[derive(Default)]
pub(crate) struct Resources {
    ids: HashMap<TypeId, ResourceId>,
    slots: Vec<Slot>,
}

impl Resources {
    /// The id of `R`, registering it if it is new.
    pub(crate) fn register<R: Resource>(&mut self) -> ResourceId {
        *self.ids.entry(TypeId::of::<R>()).or_insert_with(|| {
            let id = ResourceId(to_u32(self.slots.len(), "resource types"));
            self.slots.push(Slot {
                name: any::type_name::<R>(),
                value: SharedCell::new(None),
            });
            id
        })
    }

    /// Stores `value`, and returns the value it replaces, if any.
    pub(crate) fn insert<R: Resource>(&mut self, value: R) -> Option<R> {
        let id = self.register::<R>();
        self.slot_mut(id)
            .replace(Box::new(value))
            .map(|old| *old.downcast().expect(SLOT_TYPE_INVARIANT))
    }

    /// Takes the value of `R` out, if there is one.
    pub(crate) fn remove<R: Resource>(&mut self) -> Option<R> {
        let id = *self.ids.get(&TypeId::of::<R>())?;
        self.slot_mut(id)
            .take()
            .map(|value| *value.downcast().expect(SLOT_TYPE_INVARIANT))
    }

    /// The value of `R`, if there is one.
    pub(crate) fn get<R: Resource>(&self) -> Option<&R> {
        self.get_by_id(*self.ids.get(&TypeId::of::<R>())?)
    }

    /// The value of `R`, if there is one.
    pub(crate) fn get_mut<R: Resource>(&mut self) -> Option<&mut R> {
        let id = *self.ids.get(&TypeId::of::<R>())?;
        self.slot_mut(id)
            .as_mut()
            .map(|value| value.downcast_mut().expect(SLOT_TYPE_INVARIANT))
    }

    /// The value of the resource `id` (of type `R`), if there is one.
    pub(crate) fn get_by_id<R: Resource>(&self, id: ResourceId) -> Option<&R> {
        self.slot(id)
            .value
            .get()
            .as_ref()
            .map(|value| value.downcast_ref().expect(SLOT_TYPE_INVARIANT))
    }

    /// The value of the resource `id` (of type `R`), if there is one, written through a shared reference.
    ///
    /// # Safety
    ///
    /// As [`SharedCell::get_unchecked_mut`]: while the returned reference is alive, no other reference to the
    /// resource may exist or be created.
    #[allow(
        clippy::mut_from_ref,
        reason = "the caller guarantees exclusive access: see the safety contract"
    )]
    pub(crate) unsafe fn get_unchecked_mut<R: Resource>(&self, id: ResourceId) -> Option<&mut R> {
        // SAFETY: forwarded to the caller.
        let value = unsafe { self.slot(id).value.get_unchecked_mut() };
        value
            .as_mut()
            .map(|value| value.downcast_mut().expect(SLOT_TYPE_INVARIANT))
    }

    /// Whether the world holds a value of the resource `id`.
    pub(crate) fn contains(&self, id: ResourceId) -> bool {
        self.slot(id).value.get().is_some()
    }

    /// The type name of the resource `id`, for diagnostics.
    pub(crate) fn name(&self, id: ResourceId) -> &'static str {
        self.slot(id).name
    }

    fn slot(&self, id: ResourceId) -> &Slot {
        &self.slots[id.0 as usize]
    }

    fn slot_mut(&mut self, id: ResourceId) -> &mut Option<Box<dyn Any + Send + Sync>> {
        self.slots[id.0 as usize].value.get_mut()
    }
}
