//! The world: the entities, their components and the resources of a game.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::archetype::{Archetype, Archetypes, ColumnKey};
use crate::bundle::Bundle;
use crate::column::{typed, typed_mut};
use crate::component::{Component, ComponentId, Components};
use crate::entity::{Entities, Entity, Location};
use crate::raw::{QueryData, QueryIter, query_world};
use crate::resource::{Resource, Resources};
use crate::serialise::{SerialiseError, TypeRegistry};
use crate::snapshot::{Restorer, Snapshot};

/// The identifier of the next world made, so that a snapshot knows the world it captured.
static NEXT_WORLD_ID: AtomicU64 = AtomicU64::new(0);

/// The state of a game: its entities, their components and its resources.
///
/// The entities that have the same set of components share an archetype, which stores each
/// component in its own contiguous array. Adding a component to an entity or removing one moves
/// the entity to another archetype.
///
/// Its state can be captured in a [`Snapshot`] and restored later, and written to and read from
/// a binary or a text format (see [`to_binary`](Self::to_binary) and [`to_text`](Self::to_text)).
pub struct World {
    /// Tells this world apart from the others, for snapshots.
    id: u64,
    entities: Entities,
    components: Components,
    archetypes: Archetypes,
    resources: Resources,
    /// The components of the bundle being spawned, in the order of the bundle, reused between
    /// spawns.
    bundle_ids: Vec<ComponentId>,
    /// The same components, sorted, reused between spawns.
    sorted_ids: Vec<ComponentId>,
    /// What restoring a snapshot needs, reused between restores.
    restorer: Restorer,
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    /// Makes an empty world.
    #[must_use]
    pub fn new() -> Self {
        let components = Components::default();
        Self {
            id: NEXT_WORLD_ID.fetch_add(1, Ordering::Relaxed),
            entities: Entities::default(),
            archetypes: Archetypes::new(&components),
            restorer: Restorer::new(&components),
            components,
            resources: Resources::default(),
            bundle_ids: Vec::new(),
            sorted_ids: Vec::new(),
        }
    }

    /// The number of living entities.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Whether the world has no living entity.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Makes a new entity with the components of `bundle`.
    ///
    /// # Panics
    ///
    /// Panics if `bundle` holds a component type twice, if the world already holds 2^32 - 1
    /// entities, or if a component type of `bundle` is serialised under the same name as another
    /// component type of the world (see [`SerialiseMode`](crate::SerialiseMode)).
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Entity {
        self.bundle_ids.clear();
        B::register(&mut self.components, &mut self.bundle_ids);
        self.sorted_ids.clone_from(&self.bundle_ids);
        self.sorted_ids.sort_unstable();
        if let Some(pair) = self.sorted_ids.windows(2).find(|pair| pair[0] == pair[1]) {
            panic!("a bundle holds `{}` twice", self.components.name(pair[0]));
        }
        let index = self
            .archetypes
            .get_or_create(&self.sorted_ids, &self.components);
        let archetype = self.archetypes.get_mut(index);
        let entity = self.entities.alloc(Location::new(index, archetype.len()));
        archetype.push_entity(entity);
        bundle.push(&mut self.bundle_ids.iter(), archetype);
        entity
    }

    /// Removes `entity` and drops its components, and returns whether it was alive.
    ///
    /// # Panics
    ///
    /// Resumes the panic of the drop of a component, if one panics. The entity is despawned and
    /// its other components are dropped all the same, so the world stays consistent.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        let Some(location) = self.entities.free(entity) else {
            return false;
        };
        let archetype = self.archetypes.get_mut(location.archetype());
        let (moved, panic) = archetype.swap_remove(location.row());
        if let Some(moved) = moved {
            self.entities.set_location(moved, location);
        }
        if let Some(payload) = panic {
            std::panic::resume_unwind(payload);
        }
        true
    }

    /// Whether `entity` is alive: spawned by this world and not despawned since.
    #[must_use]
    pub fn contains(&self, entity: Entity) -> bool {
        self.entities.location(entity).is_some()
    }

    /// Adds `component` to `entity`, and returns the component of the same type it replaces, if
    /// any.
    ///
    /// # Panics
    ///
    /// Panics if `entity` is not alive, if 2^32 - 1 entities already have the same components as
    /// `entity` and `component`, or if `C` is serialised under the same name as another component
    /// type of the world (see [`SerialiseMode`](crate::SerialiseMode)).
    pub fn insert<C: Component>(&mut self, entity: Entity, component: C) -> Option<C> {
        let location = self
            .entities
            .location(entity)
            .expect("components are only inserted on living entities");
        let id = self.components.register::<C>();
        let src = location.archetype();
        let archetype = self.archetypes.get_mut(src);
        if let Some(index) = archetype.column_index(ColumnKey::Component(id)) {
            let column = typed_mut::<C>(archetype.column_mut(index));
            return Some(std::mem::replace(&mut column[location.row()], component));
        }
        let dst = self.archetypes.with(src, id, &self.components);
        let new_location = Location::new(dst, self.archetypes.get(dst).len());
        let moved = self.archetypes.move_row(src, dst, location.row());
        typed_mut::<C>(self.archetypes.get_mut(dst).component_column_mut(id)).push(component);
        self.relocate(entity, location, new_location, moved);
        None
    }

    /// Removes the component `C` from `entity`, and returns it, or `None` if `entity` is not
    /// alive or has no `C`.
    pub fn remove<C: Component>(&mut self, entity: Entity) -> Option<C> {
        let location = self.entities.location(entity)?;
        let id = self.components.id::<C>()?;
        let src = location.archetype();
        let index = self
            .archetypes
            .get(src)
            .column_index(ColumnKey::Component(id))?;
        let dst = self.archetypes.without(src, id, &self.components);
        let new_location = Location::new(dst, self.archetypes.get(dst).len());
        let column = typed_mut::<C>(self.archetypes.get_mut(src).column_mut(index));
        let component = column.swap_remove(location.row());
        let moved = self.archetypes.move_row(src, dst, location.row());
        self.relocate(entity, location, new_location, moved);
        Some(component)
    }

    /// Records that `entity` moved from `old` to `new`, and that `moved`, if any, took its place
    /// at `old`.
    fn relocate(&mut self, entity: Entity, old: Location, new: Location, moved: Option<Entity>) {
        self.entities.set_location(entity, new);
        if let Some(moved) = moved {
            self.entities.set_location(moved, old);
        }
    }

    /// The component `C` of `entity`, or `None` if `entity` is not alive or has no `C`.
    #[must_use]
    pub fn get<C: Component>(&self, entity: Entity) -> Option<&C> {
        let location = self.entities.location(entity)?;
        let id = self.components.id::<C>()?;
        let archetype = self.archetypes.get(location.archetype());
        let index = archetype.column_index(ColumnKey::Component(id))?;
        typed::<C>(archetype.column(index)).get(location.row())
    }

    /// The component `C` of `entity`, mutably, or `None` if `entity` is not alive or has no `C`.
    pub fn get_mut<C: Component>(&mut self, entity: Entity) -> Option<&mut C> {
        let location = self.entities.location(entity)?;
        let id = self.components.id::<C>()?;
        let archetype = self.archetypes.get_mut(location.archetype());
        let index = archetype.column_index(ColumnKey::Component(id))?;
        typed_mut::<C>(archetype.column_mut(index)).get_mut(location.row())
    }

    /// Iterates over the entities that have every component of the query `Q`, giving what `Q`
    /// reads and writes for each of them (see [`QueryData`]).
    ///
    /// The entities are visited archetype by archetype, each archetype in a linear pass over its
    /// arrays. Their order is not specified.
    ///
    /// # Panics
    ///
    /// Panics if `Q` names a component or [`Entity`] twice.
    pub fn query<Q: QueryData>(&mut self) -> QueryIter<'_, Q> {
        query_world(self)
    }

    /// Inserts the resource `value`, and returns the resource of the same type it replaces, if
    /// any.
    ///
    /// # Panics
    ///
    /// Panics if `R` is serialised under the same name as another resource type inserted in the
    /// world (see [`SerialiseMode`](crate::SerialiseMode)).
    pub fn insert_resource<R: Resource>(&mut self, value: R) -> Option<R> {
        self.resources.insert(value)
    }

    /// Removes the resource `R`, and returns it, if any.
    pub fn remove_resource<R: Resource>(&mut self) -> Option<R> {
        self.resources.remove()
    }

    /// The resource `R`, if any.
    #[must_use]
    pub fn resource<R: Resource>(&self) -> Option<&R> {
        self.resources.get()
    }

    /// The resource `R`, mutably, if any.
    pub fn resource_mut<R: Resource>(&mut self) -> Option<&mut R> {
        self.resources.get_mut()
    }

    /// Captures the state of the world in a new snapshot (see [`Snapshot`]).
    ///
    /// # Panics
    ///
    /// Resumes the panic of the clone of a component or a resource, if one panics.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let mut snapshot = Snapshot::new();
        self.snapshot_to(&mut snapshot);
        snapshot
    }

    /// Captures the state of the world in `snapshot`, replacing what it held, and reusing its
    /// memory: capturing every tick into the same snapshots allocates only when the world grows.
    ///
    /// # Panics
    ///
    /// Resumes the panic of the clone of a component or a resource, if one panics. The world is
    /// left as it was, and `snapshot` can no longer be restored until it captures again.
    pub fn snapshot_to(&self, snapshot: &mut Snapshot) {
        snapshot.capture(
            self.id,
            &self.entities,
            &self.components,
            &self.archetypes,
            &self.resources,
        );
    }

    /// Restores the state the world had when it captured `snapshot`.
    ///
    /// - The entities are those of the snapshot, with the same handles: the entities spawned since
    ///   are despawned, and the entities despawned since come back. The entities spawned next get
    ///   the same handles as after the capture.
    /// - The components and resources that snapshots capture (see
    ///   [`SnapshotMode`](crate::SnapshotMode)) are those of the snapshot, with its values.
    /// - The components that snapshots leave out stay, with their current values, on the entities
    ///   alive both now and in the snapshot. The entities that come back do not have any. The
    ///   resources that snapshots leave out stay as they are.
    ///
    /// The archetypes whose entities did not change since the capture get their values back at
    /// once, column by column; the entities of the other archetypes are rebuilt one by one.
    ///
    /// # Panics
    ///
    /// Panics if `snapshot` was not captured from this world, or if its last capture panicked.
    ///
    /// Resumes the panic of the clone or the drop of a component or a resource, if one panics. The
    /// world then holds no entity: every entity is despawned and its components dropped, so that
    /// the world stays consistent. The resources that snapshots capture may be restored or not.
    pub fn restore(&mut self, snapshot: &Snapshot) {
        assert!(
            snapshot.captures(self.id),
            "a snapshot is only restored on the world that captured it, and once captured in full"
        );
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.restorer.restore(
                snapshot,
                &mut self.entities,
                &self.components,
                &mut self.archetypes,
                &mut self.resources,
            );
        }));
        if let Err(payload) = result {
            for archetype in self.archetypes.as_mut_slice() {
                archetype.clear();
            }
            self.restorer.clear();
            self.entities.free_all();
            resume_unwind(payload);
        }
    }

    /// Writes the state of the world to the compact binary format, for the network and the saves.
    ///
    /// The state holds every living entity, with its components whose type is serialised, and
    /// the resources whose type is serialised (see [`SerialiseMode`](crate::SerialiseMode)).
    /// [`read_binary`](Self::read_binary) reads it back.
    ///
    /// # Errors
    ///
    /// Fails if a component or a resource fails to write itself.
    ///
    /// # Panics
    ///
    /// Panics if a component or a resource writes or reads the state of a world while it writes
    /// itself.
    pub fn to_binary(&self) -> Result<Vec<u8>, SerialiseError> {
        let mut bytes = Vec::new();
        self.write_binary(&mut bytes)?;
        Ok(bytes)
    }

    /// Writes the state of the world to the compact binary format in `bytes`, replacing what it
    /// held and reusing its memory, as [`to_binary`](Self::to_binary) does.
    ///
    /// # Errors
    ///
    /// Fails if a component or a resource fails to write itself. `bytes` then holds part of the
    /// state.
    ///
    /// # Panics
    ///
    /// Panics if a component or a resource writes or reads the state of a world while it writes
    /// itself.
    pub fn write_binary(&self, bytes: &mut Vec<u8>) -> Result<(), SerialiseError> {
        crate::serialise::write_binary(
            bytes,
            &self.entities,
            &self.components,
            &self.archetypes,
            &self.resources,
        )
    }

    /// Reads a state written by [`to_binary`](Self::to_binary) or
    /// [`write_binary`](Self::write_binary), and adds it to the world.
    ///
    /// Each entity of the state is spawned, with its components, and each resource of the state
    /// replaces the resource of the same type, if any. `types` finds each component and resource
    /// type by its name. The references between the entities of the state, through [`Entity`]
    /// values in their components or in the resources, name the new entities; a reference to an
    /// entity that was not alive when the state was written gives a handle that is never alive.
    ///
    /// Read into a new world, which never held an entity, a state whose entities had the indices
    /// `0` to `n - 1` gives them the same indices.
    ///
    /// Returns the handles of the entities added, in the order of their indices in the state.
    ///
    /// # Errors
    ///
    /// Fails if `bytes` does not hold such a state, or if it holds a type that `types` does not
    /// know. The world is then left as it was.
    ///
    /// # Panics
    ///
    /// Panics if a component or a resource writes or reads the state of a world while it reads
    /// itself, or if a type of the state is serialised under the same name as another type of the
    /// world: the world is then left as it was. Panics if the drop of a replaced resource panics,
    /// once every entity and resource is added.
    pub fn read_binary(
        &mut self,
        bytes: &[u8],
        types: &TypeRegistry,
    ) -> Result<Vec<Entity>, SerialiseError> {
        crate::serialise::read_binary(
            bytes,
            types,
            &mut self.entities,
            &mut self.components,
            &mut self.archetypes,
            &mut self.resources,
        )
    }

    /// Writes the state of the world to the text format, for the scenes: easy to read and to
    /// compare in Git.
    ///
    /// The state holds what [`to_binary`](Self::to_binary) writes: the resources sorted by name,
    /// then the entities sorted by index, each with its components sorted by name.
    /// [`read_text`](Self::read_text) reads it back.
    ///
    /// # Errors
    ///
    /// Fails if a component or a resource fails to write itself.
    ///
    /// # Panics
    ///
    /// Panics if a component or a resource writes or reads the state of a world while it writes
    /// itself.
    pub fn to_text(&self) -> Result<String, SerialiseError> {
        crate::serialise::write_text(
            &self.entities,
            &self.components,
            &self.archetypes,
            &self.resources,
        )
    }

    /// Writes the state of the world to the text format, as [`to_text`](Self::to_text) does, but
    /// with only the living entities for which `keep` returns `true`.
    ///
    /// The resources are all written. A reference to an entity left out is written as none, as a
    /// reference to an entity that is not alive is.
    ///
    /// # Errors
    ///
    /// Fails if a component or a resource fails to write itself.
    ///
    /// # Panics
    ///
    /// Panics if a component or a resource writes or reads the state of a world while it writes
    /// itself.
    pub fn to_text_filtered(
        &self,
        mut keep: impl FnMut(Entity) -> bool,
    ) -> Result<String, SerialiseError> {
        // The entities left out are freed in a copy of the allocator: the format then skips them,
        // and writes the references to them as none, without a check of its own per entity.
        let mut kept = Entities::default();
        kept.copy_from(&self.entities);
        for (entity, _) in self.entities.iter() {
            if !keep(entity) {
                kept.free(entity);
            }
        }
        crate::serialise::write_text(&kept, &self.components, &self.archetypes, &self.resources)
    }

    /// Reads a state written by [`to_text`](Self::to_text) or
    /// [`to_text_filtered`](Self::to_text_filtered), and adds it to the world, as
    /// [`read_binary`](Self::read_binary) does.
    ///
    /// Returns the handles of the entities added, in the order of their indices in the state.
    ///
    /// # Errors
    ///
    /// Fails if `text` does not hold such a state, or if it holds a type that `types` does not
    /// know. The message of the error gives the line and the column of the mistake. The world is
    /// then left as it was.
    ///
    /// # Panics
    ///
    /// Panics as [`read_binary`](Self::read_binary) does.
    pub fn read_text(
        &mut self,
        text: &str,
        types: &TypeRegistry,
    ) -> Result<Vec<Entity>, SerialiseError> {
        crate::serialise::read_text(
            text,
            types,
            &mut self.entities,
            &mut self.components,
            &mut self.archetypes,
            &mut self.resources,
        )
    }

    /// Every archetype, for queries.
    pub(crate) fn archetypes(&self) -> &[Archetype] {
        self.archetypes.as_slice()
    }

    /// The component types of the world, for queries.
    pub(crate) fn components(&self) -> &Components {
        &self.components
    }

    /// The resources of the world, for systems.
    pub(crate) fn resources(&self) -> &Resources {
        &self.resources
    }
}
