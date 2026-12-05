//! The world: the entities, their components and the resources of a game.

use crate::archetype::{Archetype, Archetypes, ColumnKey};
use crate::bundle::Bundle;
use crate::column::{typed, typed_mut};
use crate::component::{Component, ComponentId, Components};
use crate::entity::{Entities, Entity, Location};
use crate::raw::{QueryData, QueryIter, query_world};
use crate::resource::{Resource, Resources};

/// The state of a game: its entities, their components and its resources.
///
/// The entities that have the same set of components share an archetype, which stores each
/// component in its own contiguous array. Adding a component to an entity or removing one moves
/// the entity to another archetype.
pub struct World {
    entities: Entities,
    components: Components,
    archetypes: Archetypes,
    resources: Resources,
    /// The components of the bundle being spawned, in the order of the bundle, reused between
    /// spawns.
    bundle_ids: Vec<ComponentId>,
    /// The same components, sorted, reused between spawns.
    sorted_ids: Vec<ComponentId>,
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
            entities: Entities::default(),
            archetypes: Archetypes::new(&components),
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
    /// Panics if `bundle` holds a component type twice, or if the world already holds 2^32 - 1
    /// entities.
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
    /// Panics if `entity` is not alive, or if 2^32 - 1 entities already have the same components
    /// as `entity` and `component`.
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
