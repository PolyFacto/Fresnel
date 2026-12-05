//! Resources: the data a world holds once, outside of any entity.

use std::any::{Any, TypeId};
use std::collections::HashMap;

use crate::raw::SyncCell;

/// Data a world holds once, outside of any entity, such as the time or the state of the input.
///
/// A resource is a plain noun, without a `Resource` suffix (see `rust.md`). A world holds at most
/// one value of each resource type. The trait is implemented by hand, which marks the types meant
/// to be resources:
///
/// ```
/// use fresnel_ecs::{Resource, World};
///
/// struct Time {
///     tick: u64,
/// }
///
/// impl Resource for Time {}
///
/// let mut world = World::new();
/// world.insert_resource(Time { tick: 0 });
/// if let Some(time) = world.resource_mut::<Time>() {
///     time.tick += 1;
/// }
/// assert_eq!(world.resource::<Time>().map(|time| time.tick), Some(1));
/// ```
pub trait Resource: Send + Sync + 'static {}

/// A resource in a cell, so that the system that writes it can borrow it through a shared world.
pub(crate) type ResourceCell = SyncCell<Box<dyn Any + Send + Sync>>;

/// The resources of a world, one per type.
#[derive(Default)]
pub(crate) struct Resources {
    values: HashMap<TypeId, ResourceCell>,
}

impl Resources {
    /// Inserts `value`, and returns the value it replaces, if any.
    pub(crate) fn insert<R: Resource>(&mut self, value: R) -> Option<R> {
        self.values
            .insert(TypeId::of::<R>(), ResourceCell::new(Box::new(value)))
            .map(|cell| downcast(cell.into_inner()))
    }

    /// Removes the `R`, and returns it, if any.
    pub(crate) fn remove<R: Resource>(&mut self) -> Option<R> {
        self.values
            .remove(&TypeId::of::<R>())
            .map(|cell| downcast(cell.into_inner()))
    }

    /// The `R`, if any.
    pub(crate) fn get<R: Resource>(&self) -> Option<&R> {
        let value: &dyn Any = &**self.values.get(&TypeId::of::<R>())?.get();
        value.downcast_ref()
    }

    /// The `R`, mutably, if any.
    pub(crate) fn get_mut<R: Resource>(&mut self) -> Option<&mut R> {
        let value: &mut dyn Any = &mut **self.values.get_mut(&TypeId::of::<R>())?.get_mut();
        value.downcast_mut()
    }

    /// The cell of the `R`, if any, for systems to borrow it through a shared world.
    pub(crate) fn cell<R: Resource>(&self) -> Option<&ResourceCell> {
        self.values.get(&TypeId::of::<R>())
    }
}

/// Unboxes a resource stored under the type identifier of `R`.
///
/// # Panics
///
/// Panics if `value` is not an `R`: each resource is stored under its own type identifier.
fn downcast<R: Resource>(value: Box<dyn Any + Send + Sync>) -> R {
    let value: Box<dyn Any> = value;
    *value
        .downcast()
        .expect("each resource is stored under its own type identifier")
}
