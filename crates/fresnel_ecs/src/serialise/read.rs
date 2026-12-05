//! Reading the state of a world, shared by both formats.
//!
//! The formats hand what they read to a [`Reader`], which stages it apart from the world: if the
//! data turns out to be wrong halfway, the world is left as it was. Once all of it is read, the
//! reader adds it to the world at once.
//!
//! Each entity of the data gets its handle before any value is read, so that a value that refers
//! to an entity reads the handle of that entity (see [`entity`](super::entity)). The handles are
//! the ones the world gives next, in the order of the indices of the entities in the data: read
//! into a new world, which never held an entity, data whose entities have the indices `0` to
//! `n - 1` gives them the same indices.

use std::any::Any;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::archetype::Archetypes;
use crate::column::Column;
use crate::component::{ComponentId, Components};
use crate::entity::{Entities, Entity, Location};
use crate::resource::Resources;
use crate::serialise::entity::ReadScope;
use crate::serialise::registry::{ResourceType, TypeRegistry};
use crate::serialise::{SerialiseError, SerialiseFns};

/// The state of a world being read, staged apart from the world.
pub(crate) struct Reader<'a> {
    types: &'a TypeRegistry,
    /// The world the state is read into, which the reader changes only in `finish`.
    entities: &'a mut Entities,
    components: &'a mut Components,
    archetypes: &'a mut Archetypes,
    world_resources: &'a mut Resources,
    scope: ReadScope,
    /// The entities read, by set of components: these tables are not archetypes of the world.
    staging: Archetypes,
    /// Where each entity of the data waits in `staging`, in the order of their indices.
    staged: Vec<Option<Location>>,
    /// The resources read, with their types, by name.
    resources: HashMap<&'static str, (ResourceType, Box<dyn Any + Send + Sync>)>,
    /// The entity being read value by value, if any: its position among the entities of the data.
    current: Option<usize>,
    /// The components of the entity being read, sorted once it is read.
    current_ids: Vec<ComponentId>,
    /// The component of each type of the entity being read, by type: one row at most.
    current_values: HashMap<ComponentId, Box<dyn Column>>,
}

impl<'a> Reader<'a> {
    /// Starts reading data whose entities have the indices `ids`, into the world made of the
    /// other arguments.
    ///
    /// # Errors
    ///
    /// Fails if `ids` holds an index twice, or if the world cannot hold that many more entities.
    ///
    /// # Panics
    ///
    /// Panics if a world is already being written or read on the current thread.
    pub(crate) fn new(
        mut ids: Vec<u32>,
        types: &'a TypeRegistry,
        entities: &'a mut Entities,
        components: &'a mut Components,
        archetypes: &'a mut Archetypes,
        resources: &'a mut Resources,
    ) -> Result<Self, SerialiseError> {
        ids.sort_unstable();
        if let Some(id) = ids
            .windows(2)
            .find_map(|pair| (pair[0] == pair[1]).then_some(pair[0]))
        {
            return Err(SerialiseError::new(format_args!(
                "the entity {id} is in the data twice"
            )));
        }
        let mut handles = Vec::new();
        if !entities.next_handles(ids.len(), &mut handles) {
            return Err(SerialiseError::new(
                "the world cannot hold the entities of the data",
            ));
        }
        let count = ids.len();
        Ok(Self {
            types,
            staging: Archetypes::new(components),
            entities,
            components,
            archetypes,
            world_resources: resources,
            scope: ReadScope::new(ids, handles),
            staged: vec![None; count],
            resources: HashMap::new(),
            current: None,
            current_ids: Vec::new(),
            current_values: HashMap::new(),
        })
    }

    /// The component type named `name`, registered in the world.
    ///
    /// # Errors
    ///
    /// Fails if the registry has no component type named `name`.
    pub(crate) fn component(
        &mut self,
        name: &str,
    ) -> Result<(ComponentId, SerialiseFns), SerialiseError> {
        let Some(component) = self.types.component(name) else {
            return Err(SerialiseError::new(format_args!(
                "no component type is registered as `{name}`"
            )));
        };
        Ok(((component.register)(self.components), component.fns))
    }

    /// Reads the resource named `name` from `deserializer`.
    ///
    /// # Errors
    ///
    /// Fails if the registry has no resource type named `name`, if the data already held it, or
    /// if its value cannot be read.
    ///
    /// # Panics
    ///
    /// Panics if another resource type of the world is serialised as `name`.
    pub(crate) fn read_resource(
        &mut self,
        name: &str,
        deserializer: &mut dyn erased_serde::Deserializer<'_>,
    ) -> Result<(), SerialiseError> {
        let Some(resource) = self.types.resource(name) else {
            return Err(SerialiseError::new(format_args!(
                "no resource type is registered as `{name}`"
            )));
        };
        // Checked before the world changes, so that inserting the resource in `finish` does not
        // panic halfway.
        self.world_resources
            .check_name(name, resource.type_id, resource.type_name);
        let Entry::Vacant(entry) = self.resources.entry(resource.fns.name) else {
            return Err(SerialiseError::new(format_args!(
                "the resource `{name}` is in the data twice"
            )));
        };
        let value = (resource.fns.boxed)(deserializer).map_err(SerialiseError::new)?;
        entry.insert((resource, value));
        Ok(())
    }

    /// Stages the entities `ids` of the data, which have the components `components`, sorted and
    /// distinct, and returns the index of their table in the staging area, whose columns the
    /// caller fills next, in the order of `ids`.
    ///
    /// # Errors
    ///
    /// Fails if one of the entities is already staged.
    pub(crate) fn stage_entities(
        &mut self,
        ids: &[u32],
        components: &[ComponentId],
    ) -> Result<usize, SerialiseError> {
        let table = self.staging.get_or_create(components, self.components);
        for &id in ids {
            self.stage_entity(id, table)?;
        }
        Ok(table)
    }

    /// Reads the values of the component `id` of `count` entities of the table `table` from
    /// `deserializer`, after the values read before.
    ///
    /// # Errors
    ///
    /// Fails if the values cannot be read, or if the data does not hold exactly `count` of them.
    pub(crate) fn read_column(
        &mut self,
        table: usize,
        id: ComponentId,
        fns: SerialiseFns,
        count: usize,
        deserializer: &mut dyn erased_serde::Deserializer<'_>,
    ) -> Result<(), SerialiseError> {
        let column = self.staging.get_mut(table).component_column_mut(id);
        (fns.extend)(deserializer, column, count).map_err(|error| {
            SerialiseError::new(format_args!("the values of `{}`: {error}", fns.name))
        })
    }

    /// Starts reading the entity `id` of the data, component by component.
    ///
    /// # Errors
    ///
    /// Fails if the data has no entity `id`.
    pub(crate) fn begin_entity(&mut self, id: u32) -> Result<(), SerialiseError> {
        debug_assert!(self.current.is_none(), "one entity is read at a time");
        let (position, _) = self
            .scope
            .find(id)
            .ok_or_else(|| SerialiseError::new(format_args!("no entity {id} in the data")))?;
        self.current = Some(position);
        self.current_ids.clear();
        Ok(())
    }

    /// Reads the component named `name` of the entity being read from `deserializer`.
    ///
    /// # Errors
    ///
    /// Fails if the registry has no component type named `name`, if the entity already has it,
    /// or if its value cannot be read.
    pub(crate) fn read_component(
        &mut self,
        name: &str,
        deserializer: &mut dyn erased_serde::Deserializer<'_>,
    ) -> Result<(), SerialiseError> {
        let (id, fns) = self.component(name)?;
        let components = &*self.components;
        let column = self
            .current_values
            .entry(id)
            .or_insert_with(|| components.new_column(id));
        if column.len() > 0 {
            return Err(SerialiseError::new(format_args!(
                "an entity has the component `{name}` twice"
            )));
        }
        (fns.push)(deserializer, &mut **column).map_err(SerialiseError::new)?;
        self.current_ids.push(id);
        Ok(())
    }

    /// Stages the entity being read, with the components read since
    /// [`begin_entity`](Self::begin_entity).
    ///
    /// # Errors
    ///
    /// Fails if the entity is already staged.
    pub(crate) fn end_entity(&mut self) -> Result<(), SerialiseError> {
        let position = self.current.take().expect("an entity is being read");
        self.current_ids.sort_unstable();
        let table = self
            .staging
            .get_or_create(&self.current_ids, self.components);
        self.stage_position(position, table)?;
        let table = self.staging.get_mut(table);
        for id in &self.current_ids {
            let column = self
                .current_values
                .get_mut(id)
                .expect("each component read has its column");
            column.move_row(0, table.component_column_mut(*id));
        }
        Ok(())
    }

    fn stage_entity(&mut self, id: u32, table: usize) -> Result<(), SerialiseError> {
        let (position, _) = self
            .scope
            .find(id)
            .expect("the reader knows every entity of the data");
        self.stage_position(position, table)
    }

    /// Stages the entity at `position` among the entities of the data in the table `table`.
    fn stage_position(&mut self, position: usize, table: usize) -> Result<(), SerialiseError> {
        let staged = &mut self.staged[position];
        if staged.is_some() {
            return Err(SerialiseError::new("an entity is in the data twice"));
        }
        let table_ref = self.staging.get_mut(table);
        let row = table_ref.push_entity(self.scope.handle(position));
        *staged = Some(Location::new(table, row));
        Ok(())
    }

    /// Adds what was read to the world: every entity, with its components, and every resource,
    /// which replaces the resource of the same type, if any.
    ///
    /// Returns the handles of the entities added, in the order of their indices in the data.
    ///
    /// # Panics
    ///
    /// Panics if the drop of a replaced resource panics, once every entity and resource is added.
    pub(crate) fn finish(self) -> Vec<Entity> {
        debug_assert_eq!(self.staged.len(), self.scope.len());
        let Self {
            components,
            entities,
            archetypes,
            world_resources,
            scope,
            mut staging,
            staged,
            resources,
            ..
        } = self;
        // Where the entities of each staged table go: an archetype of the world, after its rows.
        // An empty table, which the data may name without any entity, adds no archetype.
        let destinations: Vec<Option<(usize, usize)>> = staging
            .as_slice()
            .iter()
            .map(|table| {
                (table.len() > 0).then(|| {
                    let archetype = archetypes.get_or_create(table.components(), components);
                    (archetype, archetypes.get(archetype).len())
                })
            })
            .collect();
        // In the order of the indices in the data, so that each entity gets the handle it was
        // given when the data was read.
        let mut added = Vec::with_capacity(staged.len());
        for (position, staged) in staged.iter().enumerate() {
            let staged = staged.expect("the formats stage every entity of the data");
            let (archetype, first_row) =
                destinations[staged.archetype()].expect("a table with an entity has a destination");
            let entity = entities.alloc(Location::new(archetype, first_row + staged.row()));
            assert_eq!(
                entity,
                scope.handle(position),
                "the world gives the handles it announced"
            );
            added.push(entity);
        }
        for (table, destination) in staging.as_mut_slice().iter_mut().zip(&destinations) {
            if let Some((archetype, _)) = *destination {
                table.append_to(archetypes.get_mut(archetype));
            }
        }
        let replaced: Vec<_> = resources
            .into_values()
            .filter_map(|(resource, value)| (resource.insert)(world_resources, value))
            .collect();
        drop(replaced);
        added
    }
}
