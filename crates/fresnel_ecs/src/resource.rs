//! Resources: the data a world holds once, outside of any entity.

use std::any::{Any, TypeId};
use std::collections::HashMap;

use crate::raw::SyncCell;
use crate::snapshot::{CloneFns, SnapshotMode};

/// Data a world holds once, outside of any entity, such as the time or the state of the input.
///
/// A resource is a plain noun, without a `Resource` suffix (see `rust.md`). A world holds at most
/// one value of each resource type. The trait is implemented by hand, which marks the types meant
/// to be resources. `SNAPSHOT` says whether the snapshots of a world capture it, as for a
/// [`Component`](crate::Component):
///
/// ```
/// use fresnel_ecs::{Resource, SnapshotMode, World};
///
/// #[derive(Clone)]
/// struct Time {
///     tick: u64,
/// }
///
/// impl Resource for Time {
///     const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
/// }
///
/// let mut world = World::new();
/// world.insert_resource(Time { tick: 0 });
/// if let Some(time) = world.resource_mut::<Time>() {
///     time.tick += 1;
/// }
/// assert_eq!(world.resource::<Time>().map(|time| time.tick), Some(1));
/// ```
pub trait Resource: Send + Sync + 'static {
    /// Whether the snapshots of a world capture this resource, and how (see
    /// [`Snapshot`](crate::Snapshot)). By default, they do not.
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::NONE;
}

/// A resource in a cell, so that the system that writes it can borrow it through a shared world.
pub(crate) type ResourceCell = SyncCell<Box<dyn Any + Send + Sync>>;

/// The copies of the resources a snapshot captures, by type.
pub(crate) type ResourceCopies = HashMap<TypeId, Box<dyn Any + Send + Sync>>;

/// The resources of a world, one per type.
#[derive(Default)]
pub(crate) struct Resources {
    values: HashMap<TypeId, ResourceCell>,
    /// How snapshots copy each resource type they capture that was ever inserted.
    snapshotted: HashMap<TypeId, CloneFns>,
}

impl Resources {
    /// Inserts `value`, and returns the value it replaces, if any.
    pub(crate) fn insert<R: Resource>(&mut self, value: R) -> Option<R> {
        if let Some(fns) = R::SNAPSHOT.clone_fns() {
            self.snapshotted.insert(TypeId::of::<R>(), fns);
        }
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

    /// Makes `copies` hold a copy of each resource that snapshots capture, and nothing else.
    pub(crate) fn capture(&self, copies: &mut ResourceCopies) {
        for (type_id, fns) in &self.snapshotted {
            let Some(cell) = self.values.get(type_id) else {
                copies.remove(type_id);
                continue;
            };
            let value: &dyn Any = &**cell.get();
            if let Some(copy) = copies.get_mut(type_id) {
                (fns.clone_value)(value, &mut **copy);
            } else {
                copies.insert(*type_id, (fns.box_value)(value));
            }
        }
    }

    /// Gives each resource that snapshots capture the value of its copy in `copies`, and removes
    /// the ones `copies` does not hold. The other resources are left as they are.
    pub(crate) fn restore(&mut self, copies: &ResourceCopies) {
        for (type_id, fns) in &self.snapshotted {
            let Some(copy) = copies.get(type_id) else {
                self.values.remove(type_id);
                continue;
            };
            let copy: &dyn Any = &**copy;
            if let Some(cell) = self.values.get_mut(type_id) {
                (fns.clone_value)(copy, &mut **cell.get_mut());
            } else {
                self.values
                    .insert(*type_id, ResourceCell::new((fns.box_value)(copy)));
            }
        }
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
