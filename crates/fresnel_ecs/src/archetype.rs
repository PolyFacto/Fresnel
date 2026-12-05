//! Archetypes: the tables that store the entities sharing the same set of components, with one
//! contiguous column per component.

use std::any::Any;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::column::{Column, ColumnCell, new_column, typed};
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

/// The index of the column of the first component: component `i` of an archetype is stored in
/// column `FIRST_COMPONENT_COLUMN + i`.
const FIRST_COMPONENT_COLUMN: usize = ENTITIES_COLUMN + 1;

/// The entities that have exactly the same set of components, stored as Structure of Arrays.
///
/// Row `i` of every column belongs to the same entity. Removing a row moves the last row into its
/// place, so that the columns stay contiguous. `pub` only so that the sealed traits of the crate
/// can name it: the module is private.
pub struct Archetype {
    /// The components of the archetype, sorted.
    components: Box<[ComponentId]>,
    /// The column of the entities, then one column per component, in the order of `components`.
    columns: Box<[ColumnCell]>,
    /// The archetype with the same components plus one, cached once found.
    with: HashMap<ComponentId, usize>,
    /// The archetype with the same components minus one, cached once found.
    without: HashMap<ComponentId, usize>,
}

impl Archetype {
    fn new(components: Box<[ComponentId]>, registry: &Components) -> Self {
        let columns = std::iter::once(new_column::<Entity>())
            .chain(components.iter().map(|&id| registry.new_column(id)))
            .map(ColumnCell::new)
            .collect();
        Self {
            components,
            columns,
            with: HashMap::new(),
            without: HashMap::new(),
        }
    }

    /// The components of the archetype, sorted.
    pub(crate) fn components(&self) -> &[ComponentId] {
        &self.components
    }

    /// The number of entities of the archetype.
    pub(crate) fn len(&self) -> usize {
        self.columns[ENTITIES_COLUMN].get().len()
    }

    /// The entities of the archetype, one per row.
    pub(crate) fn entities(&self) -> &[Entity] {
        typed(&**self.columns[ENTITIES_COLUMN].get())
    }

    /// The index of the column of `key`, or `None` if the archetype does not have it.
    pub(crate) fn column_index(&self, key: ColumnKey) -> Option<usize> {
        match key {
            ColumnKey::Entities => Some(ENTITIES_COLUMN),
            ColumnKey::Component(id) => self
                .components
                .binary_search(&id)
                .ok()
                .map(|index| FIRST_COMPONENT_COLUMN + index),
        }
    }

    /// The column at `index`.
    pub(crate) fn column(&self, index: usize) -> &dyn Column {
        &**self.columns[index].get()
    }

    /// The cell of the column at `index`, for queries to borrow it through a shared world.
    pub(crate) fn column_cell(&self, index: usize) -> &ColumnCell {
        &self.columns[index]
    }

    /// The column at `index`, mutably.
    pub(crate) fn column_mut(&mut self, index: usize) -> &mut dyn Column {
        &mut **self.columns[index].get_mut()
    }

    /// The index of the column of the component `id`.
    ///
    /// # Panics
    ///
    /// Panics if the archetype does not have the component `id`.
    pub(crate) fn component_column_index(&self, id: ComponentId) -> usize {
        self.column_index(ColumnKey::Component(id))
            .expect("the archetype has the component")
    }

    /// The column of the component `id`, mutably.
    ///
    /// # Panics
    ///
    /// Panics if the archetype does not have the component `id`.
    pub(crate) fn component_column_mut(&mut self, id: ComponentId) -> &mut dyn Column {
        let index = self.component_column_index(id);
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

    /// The column key of the column at `index`.
    fn column_key(&self, index: usize) -> ColumnKey {
        match index.checked_sub(FIRST_COMPONENT_COLUMN) {
            Some(component) => ColumnKey::Component(self.components[component]),
            None => ColumnKey::Entities,
        }
    }

    /// Moves the row `row` to a new row at the end of `dst`, and returns the entity moved into the
    /// place of the old one, if any.
    ///
    /// Only the columns that `dst` also has are moved. Every other column must have had its value
    /// at `row` removed already, and the caller pushes a value to every column of `dst` that `self`
    /// does not have right after.
    pub(crate) fn move_row(&mut self, row: usize, dst: &mut Self) -> Option<Entity> {
        for index in 0..self.columns.len() {
            if let Some(dst_index) = dst.column_index(self.column_key(index)) {
                self.columns[index]
                    .get_mut()
                    .move_row(row, dst.column_mut(dst_index));
            }
        }
        self.entities().get(row).copied()
    }

    /// Moves every row to the end of `dst`, in order, and leaves `self` empty.
    ///
    /// # Panics
    ///
    /// Panics if `dst` does not have the same components as `self`.
    pub(crate) fn append_to(&mut self, dst: &mut Self) {
        assert_eq!(
            self.components, dst.components,
            "rows are only appended to an archetype with the same components"
        );
        for (column, dst) in self.columns.iter_mut().zip(&mut dst.columns) {
            column.get_mut().append_to(&mut **dst.get_mut());
        }
    }

    /// Drops every row, even if a drop panics, after a panic that left the columns out of line.
    ///
    /// The panics of the drops are swallowed: the caller resumes the panic it is recovering from.
    pub(crate) fn clear(&mut self) {
        for column in &mut self.columns {
            // `Vec::clear` empties the column before it drops the values: it is consistent again
            // once `clear` returns or unwinds.
            let column = column.get_mut();
            drop(catch_unwind(AssertUnwindSafe(|| column.clear())));
        }
    }

    /// Drops the values at `row`, and returns the entity moved into its place, if any, and the
    /// payload of the first panic of a drop, if any.
    ///
    /// The row is removed from every column even if a drop panics, so that the columns stay
    /// aligned: the caller updates the location of the moved entity, then resumes the panic.
    pub(crate) fn swap_remove(
        &mut self,
        row: usize,
    ) -> (Option<Entity>, Option<Box<dyn Any + Send>>) {
        let mut panic = None;
        for column in &mut self.columns {
            // The column is consistent again once `swap_remove` returns or unwinds: the value is
            // out of it before it is dropped.
            let column = column.get_mut();
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| column.swap_remove(row))) {
                panic.get_or_insert(payload);
            }
        }
        (self.entities().get(row).copied(), panic)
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

    /// The number of archetypes.
    pub(crate) fn len(&self) -> usize {
        self.archetypes.len()
    }

    /// Every archetype, for queries.
    pub(crate) fn as_slice(&self) -> &[Archetype] {
        &self.archetypes
    }

    /// Every archetype, mutably.
    pub(crate) fn as_mut_slice(&mut self) -> &mut [Archetype] {
        &mut self.archetypes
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

    /// Moves the row `row` of `src` to a new row at the end of `dst`, as [`Archetype::move_row`]
    /// does, and returns the entity moved into the place of the old one, if any.
    ///
    /// # Panics
    ///
    /// Panics if `src` and `dst` are the same archetype.
    pub(crate) fn move_row(&mut self, src: usize, dst: usize, row: usize) -> Option<Entity> {
        let [src, dst] = self
            .archetypes
            .get_disjoint_mut([src, dst])
            .expect("an entity moves between two different archetypes");
        src.move_row(row, dst)
    }
}
