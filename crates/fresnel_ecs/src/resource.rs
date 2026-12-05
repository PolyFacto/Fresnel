//! Resources: the data a world holds once, outside of any entity.

use std::any::{Any, TypeId, type_name};
use std::collections::HashMap;

use crate::raw::SyncCell;
use crate::serialise::{SerialiseFns, SerialiseMode};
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

    /// Whether the state of a world written to the binary or the text format holds this
    /// resource, and under which name (see [`SerialiseMode`]). By default, it does not.
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::NONE;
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
    /// How the formats write each serialised resource type that was ever inserted.
    serialised: HashMap<TypeId, SerialiseFns>,
    /// The serialised resource types that were ever inserted, by name, with the name of the type.
    names: HashMap<&'static str, (TypeId, &'static str)>,
}

impl Resources {
    /// Inserts `value`, and returns the value it replaces, if any.
    ///
    /// # Panics
    ///
    /// Panics if `R` is serialised under the same name as another resource type.
    pub(crate) fn insert<R: Resource>(&mut self, value: R) -> Option<R> {
        if let Some(fns) = R::SERIALISE.fns() {
            let type_id = TypeId::of::<R>();
            self.check_name(fns.name, type_id, type_name::<R>());
            self.names.insert(fns.name, (type_id, type_name::<R>()));
            self.serialised.insert(type_id, fns);
        }
        if let Some(fns) = R::SNAPSHOT.clone_fns() {
            self.snapshotted.insert(TypeId::of::<R>(), fns);
        }
        self.values
            .insert(TypeId::of::<R>(), ResourceCell::new(Box::new(value)))
            .map(|cell| downcast(cell.into_inner()))
    }

    /// Checks that no resource type other than the one `type_id` names, whose name is
    /// `type_name`, is serialised as `name`.
    ///
    /// # Panics
    ///
    /// Panics if another resource type inserted in the world is serialised as `name`.
    pub(crate) fn check_name(&self, name: &str, type_id: TypeId, type_name: &str) {
        if let Some(&(other, other_name)) = self.names.get(name) {
            assert!(
                other == type_id,
                "`{other_name}` and `{type_name}` are both serialised as `{name}`"
            );
        }
    }

    /// Inserts `value`, an `R`, and returns the value it replaces, if any.
    ///
    /// # Panics
    ///
    /// Panics if `value` is not an `R`, or if `R` is serialised under the same name as another
    /// resource type.
    pub(crate) fn insert_boxed<R: Resource>(
        &mut self,
        value: Box<dyn Any + Send + Sync>,
    ) -> Option<Box<dyn Any + Send>> {
        let replaced = self.insert(downcast::<R>(value))?;
        Some(Box::new(replaced))
    }

    /// The name and the value of each serialised resource, sorted by name.
    pub(crate) fn serialised(&self) -> Vec<(&'static str, &dyn erased_serde::Serialize)> {
        let mut values: Vec<_> = self
            .serialised
            .iter()
            .filter_map(|(type_id, fns)| {
                let value: &dyn Any = &**self.values.get(type_id)?.get();
                Some((fns.name, (fns.value)(value)))
            })
            .collect();
        values.sort_unstable_by_key(|&(name, _)| name);
        values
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
