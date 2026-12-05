//! Components: the data attached to entities, and the registry that gives each component type
//! its identifier in a world.

use std::any::{TypeId, type_name};
use std::collections::HashMap;

use crate::column::{Column, new_column};
use crate::serialise::{SerialiseFns, SerialiseMode};
use crate::snapshot::{CloneFns, SnapshotMode};

/// Data attached to an entity, such as a position or a velocity.
///
/// A component is a plain noun, without a `Component` suffix (see `rust.md`). An entity holds at
/// most one value of each component type. The trait is implemented by hand, which marks the
/// types meant to be components:
///
/// ```
/// use fresnel_ecs::{Component, SnapshotMode};
///
/// #[derive(Clone)]
/// struct Position {
///     x: f32,
///     y: f32,
/// }
///
/// // Part of the simulation: snapshots capture it.
/// impl Component for Position {
///     const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
/// }
///
/// struct Sparkle {
///     age: f32,
/// }
///
/// // Part of the presentation: snapshots leave it out.
/// impl Component for Sparkle {}
/// ```
pub trait Component: Send + Sync + 'static {
    /// Whether the snapshots of a world capture this component, and how (see
    /// [`Snapshot`](crate::Snapshot)). By default, they do not.
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::NONE;

    /// Whether the state of a world written to the binary or the text format holds this
    /// component, and under which name (see [`SerialiseMode`]). By default, it does not.
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::NONE;
}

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
    /// How snapshots copy the type, or `None` if they leave it out.
    snapshot: Option<CloneFns>,
    /// How the formats write and read the type, or `None` if they leave it out.
    serialise: Option<SerialiseFns>,
}

/// The component types of a world.
///
/// `pub` only so that the sealed traits of the crate can name it: the module is private.
#[derive(Default)]
pub struct Components {
    ids: HashMap<TypeId, ComponentId>,
    infos: Vec<ComponentInfo>,
    /// The serialised component types, by name.
    names: HashMap<&'static str, ComponentId>,
}

impl Components {
    /// The identifier of `C`, registered first if needed.
    ///
    /// # Panics
    ///
    /// Panics if `C` is serialised under the same name as another component type.
    pub(crate) fn register<C: Component>(&mut self) -> ComponentId {
        if let Some(&id) = self.ids.get(&TypeId::of::<C>()) {
            return id;
        }
        let id = ComponentId(self.infos.len());
        let serialise = C::SERIALISE.fns();
        if let Some(fns) = serialise
            && let Some(&other) = self.names.get(fns.name)
        {
            panic!(
                "`{}` and `{}` are both serialised as `{}`",
                self.name(other),
                type_name::<C>(),
                fns.name
            );
        }
        if let Some(fns) = serialise {
            self.names.insert(fns.name, id);
        }
        self.infos.push(ComponentInfo {
            name: type_name::<C>(),
            new_column: new_column::<C>,
            snapshot: C::SNAPSHOT.clone_fns(),
            serialise,
        });
        self.ids.insert(TypeId::of::<C>(), id);
        id
    }

    /// The identifier of `C`, or `None` if `C` was never registered: no archetype has it.
    pub(crate) fn id<C: Component>(&self) -> Option<ComponentId> {
        self.ids.get(&TypeId::of::<C>()).copied()
    }

    /// Makes an empty column for the component `id`.
    pub(crate) fn new_column(&self, id: ComponentId) -> Box<dyn Column> {
        (self.infos[id.0].new_column)()
    }

    /// How snapshots copy the component `id`, or `None` if they leave it out.
    pub(crate) fn snapshot(&self, id: ComponentId) -> Option<CloneFns> {
        self.infos[id.0].snapshot
    }

    /// How the formats write and read the component `id`, or `None` if they leave it out.
    pub(crate) fn serialise(&self, id: ComponentId) -> Option<SerialiseFns> {
        self.infos[id.0].serialise
    }

    /// The name of the type of the component `id`.
    pub(crate) fn name(&self, id: ComponentId) -> &'static str {
        self.infos[id.0].name
    }
}
