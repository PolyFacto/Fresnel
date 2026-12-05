//! The registry that finds the component and resource types by the name the formats give them.

use std::any::{Any, TypeId, type_name};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::component::{Component, ComponentId, Components};
use crate::resource::{Resource, Resources};
use crate::serialise::SerialiseFns;

/// The component and resource types that the state of a world read from the binary or the text
/// format may hold, found by the name their `SERIALISE` constant gives them (see
/// [`SerialiseMode`](crate::SerialiseMode)).
///
/// A game makes one registry, with every type it serialises, and reads each state with it:
///
/// ```
/// use fresnel_ecs::{Component, Resource, SerialiseMode, TypeRegistry, World};
/// use serde::{Deserialize, Serialize};
///
/// #[derive(Serialize, Deserialize)]
/// struct Health(u32);
/// impl Component for Health {
///     const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("health");
/// }
///
/// #[derive(Serialize, Deserialize)]
/// struct Score(u64);
/// impl Resource for Score {
///     const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("score");
/// }
///
/// let mut types = TypeRegistry::new();
/// types.register_component::<Health>().register_resource::<Score>();
///
/// let mut world = World::new();
/// world.spawn(Health(10));
/// world.insert_resource(Score(3));
/// let bytes = world.to_binary()?;
///
/// let mut copy = World::new();
/// copy.read_binary(&bytes, &types)?;
/// assert_eq!(copy.len(), 1);
/// # Ok::<(), fresnel_ecs::SerialiseError>(())
/// ```
#[derive(Default)]
pub struct TypeRegistry {
    components: HashMap<&'static str, ComponentType>,
    resources: HashMap<&'static str, ResourceType>,
}

/// What reading needs to know about a component type.
#[derive(Clone, Copy)]
pub(crate) struct ComponentType {
    type_id: TypeId,
    /// Registers the type in a world.
    pub(crate) register: fn(&mut Components) -> ComponentId,
    pub(crate) fns: SerialiseFns,
}

/// Inserts a resource, boxed, in a world, and returns the one it replaces, if any.
type InsertResource = fn(&mut Resources, Box<dyn Any + Send + Sync>) -> Option<Box<dyn Any + Send>>;

/// What reading needs to know about a resource type.
#[derive(Clone, Copy)]
pub(crate) struct ResourceType {
    pub(crate) type_id: TypeId,
    /// The name of the type, for panic messages.
    pub(crate) type_name: &'static str,
    /// Inserts a resource of the type in a world.
    pub(crate) insert: InsertResource,
    pub(crate) fns: SerialiseFns,
}

impl TypeRegistry {
    /// Makes an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers the component type `C`, and returns the registry.
    ///
    /// # Panics
    ///
    /// Panics if `C` is not serialised (its `SERIALISE` is [`SerialiseMode::NONE`]), or if another
    /// component type is registered under the same name.
    ///
    /// [`SerialiseMode::NONE`]: crate::SerialiseMode::NONE
    pub fn register_component<C: Component>(&mut self) -> &mut Self {
        let fns = serialised::<C>(C::SERIALISE.fns());
        let entry = ComponentType {
            type_id: TypeId::of::<C>(),
            register: Components::register::<C>,
            fns,
        };
        insert(&mut self.components, fns.name, entry, |entry| entry.type_id);
        self
    }

    /// Registers the resource type `R`, and returns the registry.
    ///
    /// # Panics
    ///
    /// Panics if `R` is not serialised (its `SERIALISE` is [`SerialiseMode::NONE`]), or if another
    /// resource type is registered under the same name.
    ///
    /// [`SerialiseMode::NONE`]: crate::SerialiseMode::NONE
    pub fn register_resource<R: Resource>(&mut self) -> &mut Self {
        let fns = serialised::<R>(R::SERIALISE.fns());
        let entry = ResourceType {
            type_id: TypeId::of::<R>(),
            type_name: type_name::<R>(),
            insert: Resources::insert_boxed::<R>,
            fns,
        };
        insert(&mut self.resources, fns.name, entry, |entry| entry.type_id);
        self
    }

    /// The component type named `name`, if any.
    pub(crate) fn component(&self, name: &str) -> Option<ComponentType> {
        self.components.get(name).copied()
    }

    /// The resource type named `name`, if any.
    pub(crate) fn resource(&self, name: &str) -> Option<ResourceType> {
        self.resources.get(name).copied()
    }
}

/// The functions of the type `T`, which is serialised.
///
/// # Panics
///
/// Panics if `fns` is `None`: `T` is not serialised.
fn serialised<T>(fns: Option<SerialiseFns>) -> SerialiseFns {
    fns.unwrap_or_else(|| {
        panic!(
            "`{}` is registered, but it is not serialised: its `SERIALISE` is `NONE`",
            type_name::<T>()
        )
    })
}

/// Inserts `entry` under `name`, unless the same type is already there.
///
/// # Panics
///
/// Panics if another type is registered under `name`.
fn insert<T>(
    types: &mut HashMap<&'static str, T>,
    name: &'static str,
    entry: T,
    type_id: fn(&T) -> TypeId,
) {
    match types.entry(name) {
        Entry::Vacant(vacant) => {
            vacant.insert(entry);
        }
        Entry::Occupied(occupied) => assert!(
            type_id(occupied.get()) == type_id(&entry),
            "two types are registered under the name `{name}`"
        ),
    }
}
