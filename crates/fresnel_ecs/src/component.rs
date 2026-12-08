//! Components: the data attached to entities, and the registry of their types.

use std::any::{self, TypeId};
use std::collections::HashMap;

use crate::column::{ColumnCell, new_column};
use crate::index::to_u32;

/// Data that can be attached to an entity.
///
/// A type opts in explicitly, so that no type becomes a component by accident:
///
/// ```
/// struct Position {
///     x_m: f32,
///     y_m: f32,
/// }
///
/// impl fresnel_ecs::Component for Position {}
/// ```
///
/// Components are `Send + Sync` so that systems can run on several threads, and `'static` since the world owns
/// them. Zero-sized types (tags) take no memory per entity.
pub trait Component: Send + Sync + 'static {}

/// Index of a component type in its world's registry.
///
/// `pub` only because queries reach it through their sealed traits (see [`crate::Query`]): its module is
/// private, so it cannot be named outside the crate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentId(u32);

impl ComponentId {
    /// The id at `index` of a registry, for tests that need ids without registering types.
    #[cfg(test)]
    pub(crate) const fn from_index(index: u32) -> Self {
        Self(index)
    }
}

/// Sorts `ids` and returns a component that appears in it more than once, if any.
pub(crate) fn sort_finding_duplicate(ids: &mut [ComponentId]) -> Option<ComponentId> {
    ids.sort_unstable();
    ids.windows(2)
        .find(|pair| pair[0] == pair[1])
        .map(|pair| pair[0])
}

/// What the storage needs to know about a component type.
///
/// `pub` only because bundles report the components they hold through it (see [`crate::bundle`]): its module is
/// private, so it cannot be named outside the crate.
#[derive(Clone, Copy)]
pub struct ComponentInfo {
    type_id: TypeId,
    name: &'static str,
    new_column: fn() -> ColumnCell,
}

impl ComponentInfo {
    /// The metadata of `C`.
    pub(crate) fn of<C: Component>() -> Self {
        Self {
            type_id: TypeId::of::<C>(),
            name: any::type_name::<C>(),
            new_column: new_column::<C>,
        }
    }

    /// The type's name, for diagnostics.
    pub(crate) fn name(&self) -> &'static str {
        self.name
    }

    /// An empty column for this component.
    pub(crate) fn new_column(&self) -> ColumnCell {
        (self.new_column)()
    }
}

/// The component types of a world, each registered on its first use.
///
/// `pub` only because queries reach it through their sealed traits (see [`crate::Query`]): its module is
/// private, so it cannot be named outside the crate.
#[derive(Default)]
pub struct Components {
    ids: HashMap<TypeId, ComponentId>,
    infos: Vec<ComponentInfo>,
}

impl Components {
    /// The id of `info`'s type, registering it if it is new.
    pub(crate) fn register(&mut self, info: ComponentInfo) -> ComponentId {
        *self.ids.entry(info.type_id).or_insert_with(|| {
            let id = ComponentId(to_u32(self.infos.len(), "component types"));
            self.infos.push(info);
            id
        })
    }

    /// The id of `C`, registering it if it is new.
    pub(crate) fn register_type<C: Component>(&mut self) -> ComponentId {
        self.register(ComponentInfo::of::<C>())
    }

    /// The id of `C`, or `None` if no entity of this world ever had it.
    pub(crate) fn id<C: Component>(&self) -> Option<ComponentId> {
        self.ids.get(&TypeId::of::<C>()).copied()
    }

    /// The metadata of a registered component.
    pub(crate) fn info(&self, id: ComponentId) -> &ComponentInfo {
        &self.infos[id.0 as usize]
    }
}
