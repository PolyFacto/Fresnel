//! The world: entities, their components, and the operations that change them.

use std::mem;
use std::sync::atomic::{AtomicU64, Ordering};

use fresnel_core::profile_count;

use crate::archetype::{ArchetypeId, Archetypes, Transition};
use crate::bundle::{Bundle, Bundles};
use crate::column::{typed, typed_mut};
use crate::component::{Component, ComponentId, Components};
use crate::entity::{Entities, Entity, Location};
use crate::error::Error;
use crate::resource::{Resource, Resources};
use crate::table::MovedRow;

/// The id the next world gets.
static NEXT_WORLD_ID: AtomicU64 = AtomicU64::new(0);

/// Identifies a world among those of the process, so that a query is only used with the world it was created
/// for: its cached archetype ids mean nothing in another world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WorldId(u64);

impl WorldId {
    /// An id no other world has.
    fn new() -> Self {
        Self(NEXT_WORLD_ID.fetch_add(1, Ordering::Relaxed))
    }
}

/// A set of entities and their components, and the world's resources.
///
/// ```
/// use fresnel_ecs::{Component, World};
///
/// struct Health(u32);
/// impl Component for Health {}
/// struct Burning;
/// impl Component for Burning {}
///
/// let mut world = World::new();
/// let enemy = world.spawn((Health(100),));
/// world.insert(enemy, Burning)?;
/// world.get_mut::<Health>(enemy).expect("the enemy has health").0 -= 10;
/// assert_eq!(world.get::<Health>(enemy).map(|health| health.0), Some(90));
/// world.despawn(enemy)?;
/// assert!(!world.is_alive(enemy));
/// # Ok::<(), fresnel_ecs::Error>(())
/// ```
pub struct World {
    id: WorldId,
    entities: Entities,
    components: Components,
    archetypes: Archetypes,
    bundles: Bundles,
    resources: Resources,
}

impl Default for World {
    fn default() -> Self {
        Self {
            id: WorldId::new(),
            entities: Entities::default(),
            components: Components::default(),
            archetypes: Archetypes::default(),
            bundles: Bundles::default(),
            resources: Resources::default(),
        }
    }
}

impl World {
    /// An empty world.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an entity with the components of `bundle`, and returns its handle.
    ///
    /// # Panics
    ///
    /// If `bundle` holds the same component type twice.
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Entity {
        let info = self
            .bundles
            .info::<B>(&mut self.components, &mut self.archetypes);
        let table = self.archetypes.get_mut(info.archetype()).table_mut();
        let entity = self
            .entities
            .alloc(Location::new(info.archetype(), table.len()));
        bundle.push_into(table.push_row(entity), info.field_columns());
        profile_count!("ecs.spawned", 1);
        entity
    }

    /// Destroys `entity` and drops its components. Every handle to it becomes stale.
    ///
    /// # Errors
    ///
    /// [`Error::NotAlive`] if `entity` is not alive.
    pub fn despawn(&mut self, entity: Entity) -> Result<(), Error> {
        let location = self
            .entities
            .free(entity)
            .ok_or(Error::NotAlive { entity })?;
        let row = location.row();
        let replacement = self
            .archetypes
            .get_mut(location.archetype())
            .table_mut()
            .drop_row(row);
        self.relocate(replacement, location);
        profile_count!("ecs.despawned", 1);
        Ok(())
    }

    /// Whether `entity` is alive in this world.
    #[must_use]
    pub fn is_alive(&self, entity: Entity) -> bool {
        self.entities.location(entity).is_some()
    }

    /// The live entity whose [index](Entity::index) is `index`, if any: how a handle stored outside Rust, as its
    /// index and some of its generation, is found again.
    #[must_use]
    pub fn entity_at(&self, index: u32) -> Option<Entity> {
        self.entities.live_at(index)
    }

    /// Number of live entities.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Whether the world has no live entity.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Adds `component` to `entity`, or replaces the one it has and returns the old value.
    ///
    /// Adding a component the entity does not have moves it to another archetype.
    ///
    /// # Errors
    ///
    /// [`Error::NotAlive`] if `entity` is not alive.
    pub fn insert<C: Component>(
        &mut self,
        entity: Entity,
        component: C,
    ) -> Result<Option<C>, Error> {
        let location = self.location(entity)?;
        let id = self.components.register_type::<C>();
        let source = self.archetypes.get_mut(location.archetype());
        if let Some(column) = source.column_of(id) {
            let values = typed_mut::<C>(source.table_mut().column_mut(column));
            return Ok(Some(mem::replace(&mut values[location.row()], component)));
        }
        let target = self.target(location, id, Transition::Insert);
        let moved = self
            .archetypes
            .move_inserting(location, target, id, component);
        self.finish_move(entity, location, target, &moved);
        Ok(None)
    }

    /// Takes `component` away from `entity` and returns it, or returns `None` if the entity does not have it.
    ///
    /// Removing a component moves the entity to another archetype.
    ///
    /// # Errors
    ///
    /// [`Error::NotAlive`] if `entity` is not alive.
    pub fn remove<C: Component>(&mut self, entity: Entity) -> Result<Option<C>, Error> {
        let location = self.location(entity)?;
        let Some((id, removed)) = self.column_of::<C>(location) else {
            return Ok(None);
        };
        let target = self.target(location, id, Transition::Remove);
        let (component, moved) = self
            .archetypes
            .move_removing::<C>(location, target, removed);
        self.finish_move(entity, location, target, &moved);
        Ok(Some(component))
    }

    /// `entity`'s `C`, or `None` if the entity is not alive or does not have one.
    #[must_use]
    pub fn get<C: Component>(&self, entity: Entity) -> Option<&C> {
        let location = self.entities.location(entity)?;
        let (_, column) = self.column_of::<C>(location)?;
        let table = self.archetypes.get(location.archetype()).table();
        Some(&typed::<C>(table.column(column))[location.row()])
    }

    /// `entity`'s `C`, or `None` if the entity is not alive or does not have one.
    #[must_use]
    pub fn get_mut<C: Component>(&mut self, entity: Entity) -> Option<&mut C> {
        let location = self.entities.location(entity)?;
        let (_, column) = self.column_of::<C>(location)?;
        let table = self.archetypes.get_mut(location.archetype()).table_mut();
        Some(&mut typed_mut::<C>(table.column_mut(column))[location.row()])
    }

    /// Stores `resource`, and returns the value of the same type it replaces, if any.
    pub fn insert_resource<R: Resource>(&mut self, resource: R) -> Option<R> {
        self.resources.insert(resource)
    }

    /// Takes the resource of type `R` out of the world, if it holds one.
    pub fn remove_resource<R: Resource>(&mut self) -> Option<R> {
        self.resources.remove()
    }

    /// The resource of type `R`, or `None` if the world does not hold one.
    #[must_use]
    pub fn resource<R: Resource>(&self) -> Option<&R> {
        self.resources.get()
    }

    /// The resource of type `R`, or `None` if the world does not hold one.
    #[must_use]
    pub fn resource_mut<R: Resource>(&mut self) -> Option<&mut R> {
        self.resources.get_mut()
    }

    pub(crate) fn id(&self) -> WorldId {
        self.id
    }

    pub(crate) fn components(&self) -> &Components {
        &self.components
    }

    pub(crate) fn components_mut(&mut self) -> &mut Components {
        &mut self.components
    }

    pub(crate) fn archetypes(&self) -> &Archetypes {
        &self.archetypes
    }

    pub(crate) fn resources(&self) -> &Resources {
        &self.resources
    }

    pub(crate) fn resources_mut(&mut self) -> &mut Resources {
        &mut self.resources
    }

    /// Where `entity` is stored.
    fn location(&self, entity: Entity) -> Result<Location, Error> {
        self.entities
            .location(entity)
            .ok_or(Error::NotAlive { entity })
    }

    /// `C`'s id and its column in the table of `location`, if the archetype there has `C`.
    fn column_of<C: Component>(&self, location: Location) -> Option<(ComponentId, usize)> {
        let id = self.components.id::<C>()?;
        let column = self.archetypes.get(location.archetype()).column_of(id)?;
        Some((id, column))
    }

    /// The archetype an entity stored at `location` moves to through `transition` of `component`.
    fn target(
        &mut self,
        location: Location,
        component: ComponentId,
        transition: Transition,
    ) -> ArchetypeId {
        self.archetypes.target(
            location.archetype(),
            component,
            transition,
            &self.components,
        )
    }

    /// Records that `entity`, formerly at `from`, now lives in `target`.
    fn finish_move(
        &mut self,
        entity: Entity,
        from: Location,
        target: ArchetypeId,
        moved: &MovedRow,
    ) {
        self.entities
            .set_location(entity, Location::new(target, moved.destination_row));
        self.relocate(moved.replacement, from);
    }

    /// Records that `replacement`, if any, took the row of `vacated`.
    fn relocate(&mut self, replacement: Option<Entity>, vacated: Location) {
        if let Some(replacement) = replacement {
            self.entities.set_location(replacement, vacated);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Position;
    impl Component for Position {}
    struct Velocity;
    impl Component for Velocity {}

    #[test]
    fn bundles_with_the_same_components_share_an_archetype() {
        let mut world = World::new();
        world.spawn((Position, Velocity));
        world.spawn((Velocity, Position));
        assert_eq!(world.archetypes.as_slice().len(), 1);
    }

    #[test]
    fn repeated_moves_reuse_the_archetypes_of_the_first() {
        let mut world = World::new();
        let entity = world.spawn((Position,));
        world.insert(entity, Velocity).expect("alive");
        world.remove::<Velocity>(entity).expect("alive");
        let archetypes = world.archetypes.as_slice().len();
        for _ in 0..3 {
            world.insert(entity, Velocity).expect("alive");
            world.remove::<Velocity>(entity).expect("alive");
        }
        assert_eq!(world.archetypes.as_slice().len(), archetypes);
    }
}
