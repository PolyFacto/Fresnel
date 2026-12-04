//! Archetypes: the tables that store the entities sharing the same set of components, with one
//! contiguous column per component.

use std::collections::HashMap;

use crate::column::{Column, new_column, typed};
use crate::component::{ComponentId, Components};
use crate::entity::Entity;

/// A column of an archetype, as named by a query.
///
/// `pub` only so that the sealed traits of the crate can name it: the module is private.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColumnKey {
    /// The column of the entities themselves.
    Entities,
    /// The column of a component.
    Component(ComponentId),
}

/// The index of the column of the entities, before the columns of the components.
const ENTITIES_COLUMN: usize = 0;

/// The entities that have exactly the same set of components, stored as Structure of Arrays.
///
/// Row `i` of every column belongs to the same entity. Removing a row moves the last row into its
/// place, so that the columns stay contiguous. `pub` only so that the sealed traits of the crate
/// can name it: the module is private.
pub struct Archetype {
    /// The components of the archetype, sorted.
    components: Box<[ComponentId]>,
    /// The column of the entities, then one column per component, in the order of `components`.
    columns: Box<[Box<dyn Column>]>,
    /// The archetype with the same components plus one, cached once found.
    with: HashMap<ComponentId, usize>,
    /// The archetype with the same components minus one, cached once found.
    without: HashMap<ComponentId, usize>,
}

impl Archetype {
    fn new(components: Box<[ComponentId]>, registry: &Components) -> Self {
        let columns = std::iter::once(new_column::<Entity>())
            .chain(components.iter().map(|&id| registry.new_column(id)))
            .collect();
        Self {
            components,
            columns,
            with: HashMap::new(),
            without: HashMap::new(),
        }
    }

    /// The number of entities of the archetype.
    pub(crate) fn len(&self) -> usize {
        self.columns[ENTITIES_COLUMN].len()
    }

    /// The entities of the archetype, one per row.
    pub(crate) fn entities(&self) -> &[Entity] {
        typed(&*self.columns[ENTITIES_COLUMN])
    }

    /// The index of the column of `key`, or `None` if the archetype does not have it.
    pub(crate) fn column_index(&self, key: ColumnKey) -> Option<usize> {
        match key {
            ColumnKey::Entities => Some(ENTITIES_COLUMN),
            ColumnKey::Component(id) => self
                .components
                .binary_search(&id)
                .ok()
                .map(|index| index + 1),
        }
    }

    /// The column at `index`.
    pub(crate) fn column(&self, index: usize) -> &dyn Column {
        &*self.columns[index]
    }

    /// The columns of the archetype, mutably, for queries to borrow several of them at once.
    pub(crate) fn columns_mut(&mut self) -> &mut [Box<dyn Column>] {
        &mut self.columns
    }

    /// The column at `index`, mutably.
    pub(crate) fn column_mut(&mut self, index: usize) -> &mut dyn Column {
        &mut *self.columns[index]
    }

    /// The column of the component `id`, mutably.
    ///
    /// # Panics
    ///
    /// Panics if the archetype does not have the component `id`.
    pub(crate) fn component_column_mut(&mut self, id: ComponentId) -> &mut dyn Column {
        let index = self
            .column_index(ColumnKey::Component(id))
            .expect("the archetype has the component");
        self.column_mut(index)
    }

    /// Adds a row for `entity`, and returns its index.
    ///
    /// The caller pushes a value to every column of the components right after.
    pub(crate) fn push_entity(&mut self, entity: Entity) -> usize {
        let row = self.len();
        crate::column::typed_mut::<Entity>(self.column_mut(ENTITIES_COLUMN)).push(entity);
        row
    }

    /// Drops the values at `row`, and returns the entity moved into its place, if any.
    pub(crate) fn swap_remove(&mut self, row: usize) -> Option<Entity> {
        for column in &mut self.columns {
            column.swap_remove(row);
        }
        self.entities().get(row).copied()
    }
}

/// The archetypes of a world.
pub(crate) struct Archetypes {
    archetypes: Vec<Archetype>,
    /// The archetype of each set of components, sorted.
    ids: HashMap<Box<[ComponentId]>, usize>,
}

/// The index of the archetype without any component, which every world has.
const EMPTY_ARCHETYPE: usize = 0;

impl Archetypes {
    pub(crate) fn new(registry: &Components) -> Self {
        let mut archetypes = Self {
            archetypes: Vec::new(),
            ids: HashMap::new(),
        };
        let empty = archetypes.get_or_create(&[], registry);
        debug_assert_eq!(empty, EMPTY_ARCHETYPE);
        archetypes
    }

    /// The archetype at `index`.
    pub(crate) fn get(&self, index: usize) -> &Archetype {
        &self.archetypes[index]
    }

    /// The archetype at `index`, mutably.
    pub(crate) fn get_mut(&mut self, index: usize) -> &mut Archetype {
        &mut self.archetypes[index]
    }

    /// Every archetype, mutably, for queries.
    pub(crate) fn iter_mut(&mut self) -> std::slice::IterMut<'_, Archetype> {
        self.archetypes.iter_mut()
    }

    /// The index of the archetype of `components`, created first if needed.
    ///
    /// `components` is sorted and holds each component once.
    pub(crate) fn get_or_create(
        &mut self,
        components: &[ComponentId],
        registry: &Components,
    ) -> usize {
        debug_assert!(
            components.is_sorted() && components.windows(2).all(|pair| pair[0] != pair[1]),
            "the components of an archetype are sorted and distinct"
        );
        if let Some(&index) = self.ids.get(components) {
            return index;
        }
        let index = self.archetypes.len();
        self.archetypes
            .push(Archetype::new(components.into(), registry));
        self.ids.insert(components.into(), index);
        index
    }

    /// The index of the archetype with the components of `src` plus `id`, which `src` does not
    /// have.
    pub(crate) fn with(&mut self, src: usize, id: ComponentId, registry: &Components) -> usize {
        if let Some(&dst) = self.archetypes[src].with.get(&id) {
            return dst;
        }
        let mut components = self.archetypes[src].components.to_vec();
        let position = components
            .binary_search(&id)
            .expect_err("the archetype does not have the component yet");
        components.insert(position, id);
        let dst = self.get_or_create(&components, registry);
        self.archetypes[src].with.insert(id, dst);
        self.archetypes[dst].without.insert(id, src);
        dst
    }

    /// The index of the archetype with the components of `src` minus `id`, which `src` has.
    pub(crate) fn without(&mut self, src: usize, id: ComponentId, registry: &Components) -> usize {
        if let Some(&dst) = self.archetypes[src].without.get(&id) {
            return dst;
        }
        let mut components = self.archetypes[src].components.to_vec();
        let position = components
            .binary_search(&id)
            .expect("the archetype has the component");
        components.remove(position);
        let dst = self.get_or_create(&components, registry);
        self.archetypes[src].without.insert(id, dst);
        self.archetypes[dst].with.insert(id, src);
        dst
    }

    /// Moves the row `row` of `src` to a new row of `dst`, and returns the index of the new row
    /// and the entity moved into the place of the old one, if any.
    ///
    /// Only the columns that `dst` also has are moved. Every other column of `src` must have had
    /// its value at `row` removed already, and the caller pushes a value to every column of `dst`
    /// that `src` does not have right after.
    ///
    /// # Panics
    ///
    /// Panics if `src` and `dst` are the same archetype.
    pub(crate) fn move_row(
        &mut self,
        src: usize,
        dst: usize,
        row: usize,
    ) -> (usize, Option<Entity>) {
        let [src, dst] = self
            .archetypes
            .get_disjoint_mut([src, dst])
            .expect("an entity moves between two different archetypes");
        let new_row = dst.len();
        for (index, column) in src.columns.iter_mut().enumerate() {
            let key = match index {
                ENTITIES_COLUMN => ColumnKey::Entities,
                _ => ColumnKey::Component(src.components[index - 1]),
            };
            if let Some(dst_index) = dst.column_index(key) {
                column.move_row(row, dst.column_mut(dst_index));
            }
        }
        (new_row, src.entities().get(row).copied())
    }
}
