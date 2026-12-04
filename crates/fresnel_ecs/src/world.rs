//! The world: the entities, their components and the resources of a game.

use crate::archetype::{Archetypes, ColumnKey};
use crate::bundle::Bundle;
use crate::column::{typed, typed_mut};
use crate::component::{Component, ComponentId, Components};
use crate::entity::{Entities, Entity, Location};
use crate::query::{Query, QueryIter};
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
    /// The components of the bundle being spawned, reused between spawns.
    bundle_ids: Vec<ComponentId>,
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
    /// Panics if `bundle` holds a component type twice.
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Entity {
        self.bundle_ids.clear();
        B::register(&mut self.components, &mut self.bundle_ids);
        self.bundle_ids.sort_unstable();
        if let Some(pair) = self.bundle_ids.windows(2).find(|pair| pair[0] == pair[1]) {
            panic!("a bundle holds `{}` twice", self.components.name(pair[0]));
        }
        let index = self
            .archetypes
            .get_or_create(&self.bundle_ids, &self.components);
        let archetype = self.archetypes.get_mut(index);
        let entity = self.entities.alloc(Location::new(index, archetype.len()));
        archetype.push_entity(entity);
        bundle.push(&self.components, archetype);
        entity
    }

    /// Removes `entity` and drops its components, and returns whether it was alive.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        let Some(location) = self.entities.free(entity) else {
            return false;
        };
        let archetype = self.archetypes.get_mut(location.archetype());
        if let Some(moved) = archetype.swap_remove(location.row()) {
            self.entities.set_location(moved, location);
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
    /// Panics if `entity` is not alive.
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
        let (row, moved) = self.archetypes.move_row(src, dst, location.row());
        typed_mut::<C>(self.archetypes.get_mut(dst).component_column_mut(id)).push(component);
        self.entities.set_location(entity, Location::new(dst, row));
        if let Some(moved) = moved {
            self.entities.set_location(moved, location);
        }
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
        let column = typed_mut::<C>(self.archetypes.get_mut(src).column_mut(index));
        let component = column.swap_remove(location.row());
        let (row, moved) = self.archetypes.move_row(src, dst, location.row());
        self.entities.set_location(entity, Location::new(dst, row));
        if let Some(moved) = moved {
            self.entities.set_location(moved, location);
        }
        Some(component)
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
    /// reads and writes for each of them (see [`Query`]).
    ///
    /// The entities are visited archetype by archetype, each archetype in a linear pass over its
    /// arrays. Their order is not specified.
    ///
    /// # Panics
    ///
    /// Panics if `Q` names a component or [`Entity`] twice.
    pub fn query<Q: Query>(&mut self) -> QueryIter<'_, Q> {
        QueryIter::new(self.archetypes.iter_mut(), &self.components)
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
}
