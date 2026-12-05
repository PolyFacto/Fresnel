//! Snapshots: copies of the state of a world, which the world can be restored to later.
//!
//! A snapshot captures the entities of a world and the components and resources whose type opts
//! in through its `SNAPSHOT` constant (see [`SnapshotMode`]). Capturing copies each column of each
//! archetype at once, reusing the memory of the previous capture. Restoring copies the columns
//! back at once in the archetypes whose entities did not change since; it rebuilds the others
//! entity by entity.

use std::any::Any;
use std::marker::PhantomData;

use crate::archetype::{Archetype, Archetypes, ColumnKey};
use crate::column::{Column, typed, typed_mut};
use crate::component::{ComponentId, Components};
use crate::entity::{Entities, Entity, Location};
use crate::resource::{ResourceCopies, Resources};

/// Whether the snapshots of a world capture a component or a resource type, and how.
///
/// It is the value of the `SNAPSHOT` constant of [`Component`](crate::Component) and
/// [`Resource`](crate::Resource):
///
/// - [`NONE`](Self::NONE), the default: snapshots leave the type out, and restoring a snapshot
///   leaves its values as they are. Fits the presentation, such as animations, particles or the
///   camera, which the frame schedule updates;
/// - [`CLONE`](Self::CLONE): snapshots capture the type with [`Clone`], and restoring a snapshot
///   gives it back the captured values. Fits the simulation, which the tick schedule updates and
///   which the networking rolls back.
///
/// ```
/// use fresnel_ecs::{Component, SnapshotMode};
///
/// #[derive(Clone)]
/// struct Health(u32);
///
/// impl Component for Health {
///     const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
/// }
/// ```
pub struct SnapshotMode<T: ?Sized> {
    clone_fns: Option<CloneFns>,
    /// Ties the mode to its type, without owning one.
    marker: PhantomData<fn(&T)>,
}

impl<T: ?Sized> SnapshotMode<T> {
    /// Snapshots leave the type out.
    pub const NONE: Self = Self {
        clone_fns: None,
        marker: PhantomData,
    };

    /// How snapshots copy the type, or `None` if they leave it out.
    pub(crate) fn clone_fns(&self) -> Option<CloneFns> {
        self.clone_fns
    }
}

impl<T: Clone + Send + Sync + 'static> SnapshotMode<T> {
    /// Snapshots capture the type, by cloning its values.
    ///
    /// Capturing and restoring use [`Clone::clone_from`], which reuses the memory of the values
    /// they replace; for a [`Copy`] type, they copy whole columns at once.
    pub const CLONE: Self = Self {
        clone_fns: Some(CloneFns {
            clone_column: clone_column::<T>,
            clone_row: clone_row::<T>,
            clone_value: clone_value::<T>,
            box_value: box_value::<T>,
        }),
        marker: PhantomData,
    };
}

/// The functions that copy the values of one type, which snapshots call without knowing it.
#[derive(Clone, Copy)]
pub(crate) struct CloneFns {
    /// Makes the second column, of the type, a copy of the first.
    clone_column: fn(&dyn Column, &mut dyn Column),
    /// Pushes a copy of a row of the first column, of the type, to the end of the second.
    clone_row: fn(&dyn Column, usize, &mut dyn Column),
    /// Makes the second resource, of the type, a copy of the first.
    pub(crate) clone_value: fn(&dyn Any, &mut dyn Any),
    /// Boxes a copy of a resource of the type.
    pub(crate) box_value: fn(&dyn Any) -> Box<dyn Any + Send + Sync>,
}

fn clone_column<T: Clone + 'static>(src: &dyn Column, dst: &mut dyn Column) {
    typed_mut::<T>(dst).clone_from(typed::<T>(src));
}

fn clone_row<T: Clone + 'static>(src: &dyn Column, row: usize, dst: &mut dyn Column) {
    typed_mut::<T>(dst).push(typed::<T>(src)[row].clone());
}

fn clone_value<T: Clone + 'static>(src: &dyn Any, dst: &mut dyn Any) {
    let src: &T = src
        .downcast_ref()
        .expect("each resource is stored under its own type identifier");
    let dst: &mut T = dst
        .downcast_mut()
        .expect("each resource is stored under its own type identifier");
    dst.clone_from(src);
}

fn box_value<T: Clone + Send + Sync + 'static>(src: &dyn Any) -> Box<dyn Any + Send + Sync> {
    let src: &T = src
        .downcast_ref()
        .expect("each resource is stored under its own type identifier");
    Box::new(src.clone())
}

/// A copy of the state of a [`World`](crate::World), which the world can be restored to later.
///
/// [`World::snapshot`](crate::World::snapshot) and
/// [`World::snapshot_to`](crate::World::snapshot_to) capture it, and
/// [`World::restore`](crate::World::restore) restores it. A snapshot holds:
///
/// - every entity, living or not, so that the handles are the same after a restore, and so that
///   the entities spawned after it get the same handles as the first time;
/// - the components and the resources whose type opts in, through its `SNAPSHOT` constant (see
///   [`SnapshotMode`]).
///
/// It holds no tick number: the code that takes snapshots, such as the networking, keeps the
/// tick of each of them and as many as it needs. A snapshot is only meaningful for the world that
/// captured it.
///
/// ```
/// use fresnel_ecs::{Component, Snapshot, SnapshotMode, World};
///
/// #[derive(Clone)]
/// struct Position(f32);
/// impl Component for Position {
///     const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
/// }
///
/// let mut world = World::new();
/// let ball = world.spawn(Position(0.0));
/// let snapshot = world.snapshot();
///
/// world.get_mut::<Position>(ball).unwrap().0 = 5.0;
/// world.spawn(Position(1.0));
///
/// world.restore(&snapshot);
/// assert_eq!(world.len(), 1);
/// assert_eq!(world.get::<Position>(ball).map(|position| position.0), Some(0.0));
/// ```
pub struct Snapshot {
    /// The world whose layout `tables` follows, or `None` if the snapshot never captured one.
    world: Option<u64>,
    /// Whether the last capture went through: a capture interrupted by a panic is not restored.
    complete: bool,
    entities: Entities,
    /// One table per archetype of the world, at the same index.
    tables: Vec<Table>,
    resources: ResourceCopies,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self::new()
    }
}

impl Snapshot {
    /// Makes an empty snapshot, which captures no world yet: restoring it panics.
    ///
    /// [`World::snapshot_to`](crate::World::snapshot_to) fills it, reusing its memory each time.
    #[must_use]
    pub fn new() -> Self {
        Self {
            world: None,
            complete: false,
            entities: Entities::default(),
            tables: Vec::new(),
            resources: ResourceCopies::default(),
        }
    }

    /// Whether the snapshot holds a complete capture of the world `world`.
    pub(crate) fn captures(&self, world: u64) -> bool {
        self.complete && self.world == Some(world)
    }

    /// Captures the state of the world `world`, made of the other arguments.
    pub(crate) fn capture(
        &mut self,
        world: u64,
        entities: &Entities,
        components: &Components,
        archetypes: &Archetypes,
        resources: &Resources,
    ) {
        if self.world != Some(world) {
            self.tables.clear();
            self.resources.clear();
            self.world = Some(world);
        }
        self.complete = false;
        self.entities.copy_from(entities);
        let archetypes = archetypes.as_slice();
        // A world never removes an archetype: only the archetypes made since the last capture
        // need a table.
        for archetype in &archetypes[self.tables.len()..] {
            self.tables.push(Table::new(archetype, components));
        }
        for (table, archetype) in self.tables.iter_mut().zip(archetypes) {
            table.capture(archetype);
        }
        resources.capture(&mut self.resources);
        self.complete = true;
    }
}

/// The copy of one archetype: its entities, and the columns of the components snapshots capture.
struct Table {
    entities: Vec<Entity>,
    columns: Vec<CopiedColumn>,
    /// Whether the archetype also has components that snapshots leave out.
    partial: bool,
}

/// The copy of one column of an archetype.
struct CopiedColumn {
    component: ComponentId,
    /// The index of the column in the archetype.
    index: usize,
    clone_fns: CloneFns,
    values: Box<dyn Column>,
}

impl Table {
    fn new(archetype: &Archetype, components: &Components) -> Self {
        let columns: Vec<CopiedColumn> = archetype
            .components()
            .iter()
            .filter_map(|&component| {
                let clone_fns = components.snapshot(component)?;
                Some(CopiedColumn {
                    component,
                    index: archetype
                        .column_index(ColumnKey::Component(component))
                        .expect("the archetype has its own components"),
                    clone_fns,
                    values: components.new_column(component),
                })
            })
            .collect();
        Self {
            partial: columns.len() < archetype.components().len(),
            entities: Vec::new(),
            columns,
        }
    }

    fn capture(&mut self, archetype: &Archetype) {
        self.entities.clear();
        self.entities.extend_from_slice(archetype.entities());
        for column in &mut self.columns {
            (column.clone_fns.clone_column)(archetype.column(column.index), &mut *column.values);
        }
    }

    /// Gives the copied columns back to `archetype`, which has the same entities in the same rows.
    fn restore_columns(&self, archetype: &mut Archetype) {
        for column in &self.columns {
            (column.clone_fns.clone_column)(&*column.values, archetype.column_mut(column.index));
        }
    }
}

/// What restoring a snapshot needs besides the world, kept by the world to reuse its memory.
pub(crate) struct Restorer {
    /// Whether each archetype has the same entities in the same rows as in the snapshot.
    unchanged: Vec<bool>,
    /// The components that snapshots leave out, of the entities being rebuilt, by set of
    /// components: these tables are not archetypes of the world.
    staging: Archetypes,
    /// Where the components of each entity being rebuilt wait in `staging`, by entity index.
    staged: Vec<Option<Location>>,
    /// A set of components being built.
    ids: Vec<ComponentId>,
}

impl Restorer {
    pub(crate) fn new(components: &Components) -> Self {
        Self {
            unchanged: Vec::new(),
            staging: Archetypes::new(components),
            staged: Vec::new(),
            ids: Vec::new(),
        }
    }

    /// Restores `snapshot`, captured from the world made of the other arguments.
    ///
    /// The archetypes whose entities did not change since the capture get their copied columns
    /// back at once. The entities of the other archetypes are rebuilt one by one: their copied
    /// components, plus the components that snapshots leave out and that they have now.
    ///
    /// # Panics
    ///
    /// Resumes the panic of a clone or a drop, if one panics: the caller then clears the
    /// entities, which this leaves out of line.
    pub(crate) fn restore(
        &mut self,
        snapshot: &Snapshot,
        entities: &mut Entities,
        components: &Components,
        archetypes: &mut Archetypes,
        resources: &mut Resources,
    ) {
        resources.restore(&snapshot.resources);

        // The archetypes made since the capture have no table: they had no entity then.
        self.unchanged.clear();
        self.unchanged
            .extend(
                archetypes
                    .as_slice()
                    .iter()
                    .enumerate()
                    .map(|(index, archetype)| {
                        let then = snapshot
                            .tables
                            .get(index)
                            .map_or(&[][..], |table| table.entities.as_slice());
                        archetype.entities() == then
                    }),
            );

        // An entity is in an unchanged archetype now if and only if it was in it at the capture:
        // the other entities, now and at the capture, are all in changed archetypes.
        self.staged.clear();
        self.staged.resize(snapshot.entities.index_count(), None);
        for index in 0..archetypes.len() {
            if !self.unchanged[index] {
                self.stage(archetypes.get_mut(index), &snapshot.entities, components);
            }
        }

        entities.copy_from(&snapshot.entities);
        // Every unchanged archetype gets its columns back before any entity is rebuilt: a rebuilt
        // entity may go to an unchanged archetype, after its rows of the snapshot.
        for (index, table) in snapshot.tables.iter().enumerate() {
            if self.unchanged[index] {
                table.restore_columns(archetypes.get_mut(index));
            }
        }
        for (index, table) in snapshot.tables.iter().enumerate() {
            if !self.unchanged[index] {
                self.rebuild(index, table, entities, components, archetypes);
            }
        }
    }

    /// Empties `archetype`: moves the components that snapshots leave out, of the entities alive
    /// in the snapshot, to `staging`, and drops the other values.
    fn stage(&mut self, archetype: &mut Archetype, then: &Entities, components: &Components) {
        self.ids.clear();
        self.ids.extend(
            archetype
                .components()
                .iter()
                .filter(|&&component| components.snapshot(component).is_none()),
        );
        let staging_table =
            (!self.ids.is_empty()).then(|| self.staging.get_or_create(&self.ids, components));
        // From the last row, so that no row moves.
        while let Some(&entity) = archetype.entities().last() {
            let row = archetype.len() - 1;
            let staging_table = staging_table.filter(|_| then.location(entity).is_some());
            let Some(staging_table) = staging_table else {
                if let (_, Some(payload)) = archetype.swap_remove(row) {
                    std::panic::resume_unwind(payload);
                }
                continue;
            };
            for position in 0..archetype.components().len() {
                let component = archetype.components()[position];
                if components.snapshot(component).is_some() {
                    archetype.component_column_mut(component).swap_remove(row);
                }
            }
            let dst = self.staging.get_mut(staging_table);
            let staged_row = dst.len();
            archetype.move_row(row, dst);
            self.staged[index_of(entity)] = Some(Location::new(staging_table, staged_row));
        }
    }

    /// Pushes the entities of `table`, the copy of the archetype `index`, back to the world.
    fn rebuild(
        &mut self,
        index: usize,
        table: &Table,
        entities: &mut Entities,
        components: &Components,
        archetypes: &mut Archetypes,
    ) {
        // Where an entity goes when it has no component that snapshots leave out.
        let mut bare = None;
        for (row, &entity) in table.entities.iter().enumerate() {
            let staged = self.staged[index_of(entity)].take();
            let dst = match staged {
                None if !table.partial => index,
                None => *bare.get_or_insert_with(|| {
                    self.ids.clear();
                    self.ids
                        .extend(table.columns.iter().map(|column| column.component));
                    archetypes.get_or_create(&self.ids, components)
                }),
                Some(location) => {
                    self.ids.clear();
                    self.ids
                        .extend(table.columns.iter().map(|column| column.component));
                    self.ids
                        .extend_from_slice(self.staging.get(location.archetype()).components());
                    self.ids.sort_unstable();
                    archetypes.get_or_create(&self.ids, components)
                }
            };
            let archetype = archetypes.get_mut(dst);
            let dst_row = archetype.len();
            if let Some(location) = staged {
                // Moves the entity itself too, from the column of the entities.
                let staging = self.staging.get_mut(location.archetype());
                if let Some(moved) = staging.move_row(location.row(), archetype) {
                    self.staged[index_of(moved)] = Some(location);
                }
            } else {
                archetype.push_entity(entity);
            }
            for column in &table.columns {
                (column.clone_fns.clone_row)(
                    &*column.values,
                    row,
                    archetype.component_column_mut(column.component),
                );
            }
            entities.set_location(entity, Location::new(dst, dst_row));
        }
    }

    /// Drops every value waiting in `staging`, after a panic.
    pub(crate) fn clear(&mut self) {
        for table in self.staging.as_mut_slice() {
            table.clear();
        }
    }
}

/// The index of `entity`, for the arrays indexed by entity.
fn index_of(entity: Entity) -> usize {
    entity.index() as usize
}
