//! Archetypes: the sets of components entities have, their tables, and the graph of moves between them.

mod edges;

use std::cmp::Ordering;
use std::collections::HashMap;

use fresnel_core::profile_count;

use crate::column::typed_mut;
use crate::component::{Component, ComponentId, Components};
use crate::entity::Location;
use crate::index::to_u32;
use crate::table::{MovedRow, Table};

use edges::Edges;
pub(crate) use edges::Transition;

/// Index of an archetype in its world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ArchetypeId(u32);

impl ArchetypeId {
    /// The first archetype a world creates, for tests that need any archetype id.
    #[cfg(test)]
    pub(crate) const FIRST: Self = Self(0);

    /// Position of the archetype in its world's list.
    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }
}

/// One set of components, and the table of the entities that have exactly this set.
///
/// `pub` only because queries reach it through their sealed traits (see [`crate::Query`]): its module is
/// private, so it cannot be named outside the crate.
pub struct Archetype {
    /// The components, sorted by id; column `c` of the table holds `components[c]`.
    components: Box<[ComponentId]>,
    table: Table,
    edges: Edges,
}

impl Archetype {
    /// The column of `component` in this archetype's table, or `None` if the archetype does not have it.
    pub(crate) fn column_of(&self, component: ComponentId) -> Option<usize> {
        self.components.binary_search(&component).ok()
    }

    pub(crate) fn table(&self) -> &Table {
        &self.table
    }

    pub(crate) fn table_mut(&mut self) -> &mut Table {
        &mut self.table
    }
}

/// Every archetype of a world, found by component set, linked by the moves between them.
#[derive(Default)]
pub(crate) struct Archetypes {
    archetypes: Vec<Archetype>,
    by_components: HashMap<Box<[ComponentId]>, ArchetypeId>,
}

impl Archetypes {
    pub(crate) fn get(&self, id: ArchetypeId) -> &Archetype {
        &self.archetypes[id.index()]
    }

    pub(crate) fn get_mut(&mut self, id: ArchetypeId) -> &mut Archetype {
        &mut self.archetypes[id.index()]
    }

    /// Every archetype, in id order: archetype `id` is at [`ArchetypeId::index`].
    pub(crate) fn as_slice(&self) -> &[Archetype] {
        &self.archetypes
    }

    /// Every archetype, in id order: archetype `id` is at [`ArchetypeId::index`].
    pub(crate) fn as_mut_slice(&mut self) -> &mut [Archetype] {
        &mut self.archetypes
    }

    /// The archetypes created after the first `count`, in id order.
    ///
    /// Archetypes are never removed, so a reader that remembers [`Archetypes::len`] sees only the new ones the
    /// next time.
    pub(crate) fn created_since(
        &self,
        count: usize,
    ) -> impl Iterator<Item = (ArchetypeId, &Archetype)> {
        self.archetypes
            .iter()
            .enumerate()
            .skip(count)
            .map(|(index, archetype)| (ArchetypeId(to_u32(index, "archetypes")), archetype))
    }

    /// The archetype of exactly `components` (sorted, without duplicates), created if it does not exist yet.
    pub(crate) fn get_or_create(
        &mut self,
        components: &[ComponentId],
        registry: &Components,
    ) -> ArchetypeId {
        debug_assert!(
            components.is_sorted() && components.windows(2).all(|pair| pair[0] != pair[1]),
            "an archetype's components are sorted and unique"
        );
        if let Some(&id) = self.by_components.get(components) {
            return id;
        }
        let id = ArchetypeId(to_u32(self.archetypes.len(), "archetypes"));
        let columns = components
            .iter()
            .map(|&component| registry.info(component).new_column())
            .collect();
        self.archetypes.push(Archetype {
            components: components.into(),
            table: Table::new(columns),
            edges: Edges::default(),
        });
        self.by_components.insert(components.into(), id);
        id
    }

    /// The archetype reached from `source` through `transition` of `component`.
    ///
    /// Cached in the archetype graph: only the first call for a given source, component and transition looks
    /// up (or creates) the target, and it also records the reverse transition.
    ///
    /// The source must lack `component` to insert it, and have it to remove it.
    pub(crate) fn target(
        &mut self,
        source: ArchetypeId,
        component: ComponentId,
        transition: Transition,
        registry: &Components,
    ) -> ArchetypeId {
        if let Some(target) = self.get(source).edges.get(transition, component) {
            return target;
        }
        let mut components = self.get(source).components.to_vec();
        let position = components.binary_search(&component);
        match (transition, position) {
            (Transition::Insert, Err(position)) => components.insert(position, component),
            (Transition::Remove, Ok(position)) => {
                components.remove(position);
            }
            _ => unreachable!("{transition:?} of a component the source archetype {position:?}"),
        }
        let target = self.get_or_create(&components, registry);
        self.get_mut(source)
            .edges
            .set(transition, component, target);
        self.get_mut(target)
            .edges
            .set(transition.reverse(), component, source);
        target
    }

    /// Moves the entity at `from` to `target`, the archetype of its components and `component` (whose id is
    /// `id`), and stores `component` there.
    pub(crate) fn move_inserting<C: Component>(
        &mut self,
        from: Location,
        target: ArchetypeId,
        id: ComponentId,
        component: C,
    ) -> MovedRow {
        let inserted = self
            .get(target)
            .column_of(id)
            .expect("the target archetype has the inserted component");
        let moved = self.move_row(from, target, |column| {
            Some(column + usize::from(column >= inserted))
        });
        typed_mut::<C>(self.get_mut(target).table.column_mut(inserted)).push(component);
        moved
    }

    /// Takes the value of column `removed` (a column of `C`) out of the entity at `from`, then moves the entity
    /// to `target`, the archetype of its other components.
    pub(crate) fn move_removing<C: Component>(
        &mut self,
        from: Location,
        target: ArchetypeId,
        removed: usize,
    ) -> (C, MovedRow) {
        let values = self.get_mut(from.archetype()).table.column_mut(removed);
        let component = typed_mut::<C>(values).swap_remove(from.row());
        let moved = self.move_row(from, target, |column| match column.cmp(&removed) {
            Ordering::Less => Some(column),
            Ordering::Equal => None,
            Ordering::Greater => Some(column - 1),
        });
        (component, moved)
    }

    /// Moves the row at `from` to the end of `destination`'s table (see [`Table::move_row`]).
    fn move_row(
        &mut self,
        from: Location,
        destination: ArchetypeId,
        destination_column: impl Fn(usize) -> Option<usize>,
    ) -> MovedRow {
        let (row, source) = (from.row(), from.archetype());
        profile_count!("ecs.archetype_moves", 1);
        let [source, destination] = self
            .archetypes
            .get_disjoint_mut([source.index(), destination.index()])
            .expect("a move goes between two distinct, existing archetypes");
        source
            .table
            .move_row(row, &mut destination.table, destination_column)
    }

    /// Number of archetypes.
    pub(crate) fn len(&self) -> usize {
        self.archetypes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Position;
    impl Component for Position {}

    #[test]
    fn insert_transition_records_its_reverse() {
        let mut registry = Components::default();
        let position = registry.register_type::<Position>();
        let mut archetypes = Archetypes::default();
        let empty = archetypes.get_or_create(&[], &registry);
        let target = archetypes.target(empty, position, Transition::Insert, &registry);
        assert_eq!(archetypes.get(target).column_of(position), Some(0));
        let reverse = archetypes
            .get(target)
            .edges
            .get(Transition::Remove, position);
        assert_eq!(reverse, Some(empty));
    }
}
