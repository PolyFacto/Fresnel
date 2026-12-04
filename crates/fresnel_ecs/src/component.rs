//! Components: the data attached to entities, and the registry that gives each component type
//! its identifier in a world.

use std::any::{TypeId, type_name};
use std::collections::HashMap;

use crate::column::{Column, new_column};

/// Data attached to an entity, such as a position or a velocity.
///
/// A component is a plain noun, without a `Component` suffix (see `rust.md`). An entity holds at
/// most one value of each component type. The trait is implemented by hand, which marks the
/// types meant to be components:
///
/// ```
/// use fresnel_ecs::Component;
///
/// struct Position {
///     x: f32,
///     y: f32,
/// }
///
/// impl Component for Position {}
/// ```
pub trait Component: Send + Sync + 'static {}

/// The identifier of a component type in a world: an index into its registry.
///
/// Archetypes sort their components by identifier, so that a set of components has a single
/// order. `pub` only so that the sealed traits of the crate can name it: the module is private.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ComponentId(usize);

/// What a world knows about a component type.
struct ComponentInfo {
    /// The name of the type, for panic messages.
    name: &'static str,
    /// Makes an empty column of the type.
    new_column: fn() -> Box<dyn Column>,
}

/// The component types of a world.
///
/// `pub` only so that the sealed traits of the crate can name it: the module is private.
#[derive(Default)]
pub struct Components {
    ids: HashMap<TypeId, ComponentId>,
    infos: Vec<ComponentInfo>,
}

impl Components {
    /// The identifier of `C`, registered first if needed.
    pub(crate) fn register<C: Component>(&mut self) -> ComponentId {
        let infos = &mut self.infos;
        *self.ids.entry(TypeId::of::<C>()).or_insert_with(|| {
            infos.push(ComponentInfo {
                name: type_name::<C>(),
                new_column: new_column::<C>,
            });
            ComponentId(infos.len() - 1)
        })
    }

    /// The identifier of `C`, or `None` if `C` was never registered: no archetype has it.
    pub(crate) fn id<C: Component>(&self) -> Option<ComponentId> {
        self.ids.get(&TypeId::of::<C>()).copied()
    }

    /// Makes an empty column for the component `id`.
    pub(crate) fn new_column(&self, id: ComponentId) -> Box<dyn Column> {
        (self.infos[id.0].new_column)()
    }

    /// The name of the type of the component `id`.
    pub(crate) fn name(&self, id: ComponentId) -> &'static str {
        self.infos[id.0].name
    }
}
