//! The registry of scene components: which component type each name of a scene file designates, and how to
//! read, insert, remove and write it.

use std::any::{self, Any, TypeId};
use std::collections::BTreeMap;
use std::fmt;

use fresnel_ecs::{Entity, Resource, World};
use ron::error::SpannedError;

use super::component::{SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext};
use super::component_ron_options;
use super::defaults::{self, Normalize};
use super::value::{self, BlankForm, SceneValue};
use crate::VirtualFileSystem;

/// The components scene files can hold, by name: a resource of the world.
///
/// The engine registers its own (`fresnel_app`'s `Position`, `fresnel_render`'s `Sprite` and `AnimatedSprite`)
/// when the renderer's systems are added; a game registers its components before its scenes spawn.
///
/// ```
/// # use fresnel_assets::{SaveProblem, SceneComponent, SceneLoadContext, SceneSaveContext};
/// # use fresnel_ecs::Component;
/// # struct Health(u32);
/// # impl Component for Health {}
/// # impl SceneComponent for Health {
/// #     const NAME: &'static str = "Health";
/// #     type Saved = u32;
/// #     fn from_saved(saved: u32, _: &mut SceneLoadContext) -> Self { Self(saved) }
/// #     fn to_saved(&self, _: &SceneSaveContext) -> Result<u32, SaveProblem> { Ok(self.0) }
/// # }
/// use fresnel_assets::SceneRegistry;
/// use fresnel_ecs::World;
///
/// let mut registry = SceneRegistry::new();
/// registry.register::<Health>();
/// let mut world = World::new();
/// world.insert_resource(registry);
/// ```
#[derive(Debug, Default)]
pub struct SceneRegistry {
    /// By name: in this order, scene files list the components of an entity.
    by_name: BTreeMap<&'static str, Registration>,
}

impl Resource for SceneRegistry {}

impl SceneRegistry {
    /// No component.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes `C` known to scene files, under its [`NAME`](SceneComponent::NAME); registering it again changes
    /// nothing.
    ///
    /// # Panics
    ///
    /// If another type is registered under the same name: a bug in the calling code.
    pub fn register<C: SceneComponent>(&mut self) -> &mut Self {
        let registration = Registration::of::<C>();
        let registered = self.by_name.entry(C::NAME).or_insert(registration);
        assert!(
            registered.type_id == registration.type_id,
            "`{}` and `{}` are both registered as the scene component `{}`",
            registered.type_name,
            registration.type_name,
            C::NAME
        );
        self
    }

    /// The component registered under `name`.
    pub(super) fn get(&self, name: &str) -> Option<&Registration> {
        self.by_name.get(name)
    }

    /// Every registered component, by name.
    pub(super) fn iter(&self) -> impl Iterator<Item = &Registration> {
        self.by_name.values()
    }

    /// The names of the registered components, in order: those an entity can hold in a scene file.
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.by_name.keys().copied()
    }

    /// The component named `name` of `entity` in `world`, as its saved form's value, **every field included**
    /// (scene files leave out those at their default value): what the editor's inspector shows. `None` if no
    /// component is registered under `name`, or the entity holds none.
    ///
    /// # Errors
    ///
    /// [`SaveProblem`] if the component cannot be written, such as one holding an asset made in code.
    pub fn value(
        &self,
        world: &World,
        entity: Entity,
        name: &str,
    ) -> Option<Result<SceneValue, SaveProblem>> {
        (self.get(name)?.value)(world, entity)
    }

    /// The blank value of the component named `name`, as `form` says: zeros, `false`, empty texts, each field that
    /// files can leave out at its default value. What a component added in the editor starts from. `None` if no
    /// component is registered under `name`.
    ///
    /// # Errors
    ///
    /// Why the component's saved form refuses a blank value: one of its checks, such as a number that cannot be
    /// zero.
    pub fn blank(&self, name: &str, form: BlankForm) -> Option<Result<SceneValue, String>> {
        let registration = self.get(name)?;
        Some(
            (registration.blank)(form)
                .map(|zeros| defaults::with_defaults(&zeros, registration.normalize)),
        )
    }

    /// The names of the registered components `entity` of `world` holds, in order: what its entry of a scene file
    /// would list. None if it is not alive.
    pub fn names_of<'a>(
        &'a self,
        world: &'a World,
        entity: Entity,
    ) -> impl Iterator<Item = &'static str> + 'a {
        self.by_name
            .values()
            .filter(move |registration| (registration.has)(world, entity))
            .map(|registration| registration.name)
    }
}

/// A component's value read from a scene file, of its type's [`SceneComponent::Saved`], waiting to be inserted.
pub(super) type SavedValue = Box<dyn Any>;

/// What scenes do with one component type, without naming it.
#[derive(Clone, Copy)]
pub(super) struct Registration {
    pub(super) name: &'static str,
    type_id: TypeId,
    type_name: &'static str,
    /// Reads the component's form from its RON text.
    pub(super) read: fn(&str) -> Result<SavedValue, SpannedError>,
    /// Makes the component of a value `read` gave, and inserts it into the entity, which must be alive.
    pub(super) insert: fn(SavedValue, &mut World, &VirtualFileSystem, Entity),
    /// Removes the component from the entity, which must be alive, if it holds one.
    pub(super) remove: fn(&mut World, Entity),
    /// The component of the entity as its saved form's value, every field included, or `None` if it holds none.
    pub(super) value: fn(&World, Entity) -> Option<Result<SceneValue, SaveProblem>>,
    /// Reads the component's form from its RON text, and gives it back as a value, every field included.
    pub(super) read_value: fn(&str) -> Result<SceneValue, SpannedError>,
    /// As `read_value`, the problem as text.
    pub(super) normalize: Normalize,
    /// The form's blank value, its fields with a default value at zero too.
    blank: fn(BlankForm) -> Result<SceneValue, String>,
    /// Whether the entity holds the component: never when it is not alive.
    has: fn(&World, Entity) -> bool,
}

impl Registration {
    fn of<C: SceneComponent>() -> Self {
        Self {
            name: C::NAME,
            type_id: TypeId::of::<C>(),
            type_name: any::type_name::<C>(),
            read: read::<C>,
            insert: insert::<C>,
            remove: remove::<C>,
            value: value_of::<C>,
            read_value: read_value::<C>,
            normalize: normalize::<C>,
            blank: blank::<C>,
            has: has::<C>,
        }
    }
}

impl fmt::Debug for Registration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.name, self.type_name)
    }
}

fn read<C: SceneComponent>(ron: &str) -> Result<SavedValue, SpannedError> {
    Ok(Box::new(component_ron_options().from_str::<C::Saved>(ron)?))
}

fn insert<C: SceneComponent>(
    saved: SavedValue,
    world: &mut World,
    files: &VirtualFileSystem,
    entity: Entity,
) {
    let saved = saved
        .downcast::<C::Saved>()
        .expect("read by the same registration");
    let component = C::from_saved(*saved, &mut SceneLoadContext { world, files });
    world
        .insert(entity, component)
        .expect("scenes insert into live entities");
}

fn remove<C: SceneComponent>(world: &mut World, entity: Entity) {
    world
        .remove::<C>(entity)
        .expect("scenes remove from live entities");
}

fn has<C: SceneComponent>(world: &World, entity: Entity) -> bool {
    world.get::<C>(entity).is_some()
}

fn value_of<C: SceneComponent>(
    world: &World,
    entity: Entity,
) -> Option<Result<SceneValue, SaveProblem>> {
    let component = world.get::<C>(entity)?;
    Some(
        component
            .to_saved(&SceneSaveContext { world })
            .and_then(|saved| {
                value::capture(&saved).map_err(|error| SaveProblem::Serialize {
                    message: error.to_string(),
                })
            }),
    )
}

fn read_value<C: SceneComponent>(ron: &str) -> Result<SceneValue, SpannedError> {
    let saved = component_ron_options().from_str::<C::Saved>(ron)?;
    // A form that reads always writes, but for a `Serialize` of its own refusing what its `Deserialize` took.
    value::capture(&saved).map_err(|error| SpannedError {
        code: ron::Error::Message(error.to_string()),
        span: ron::error::Span {
            start: ron::error::Position { line: 1, col: 1 },
            end: ron::error::Position { line: 1, col: 1 },
        },
    })
}

fn normalize<C: SceneComponent>(ron: &str) -> Result<SceneValue, String> {
    read_value::<C>(ron).map_err(|error| error.to_string())
}

fn blank<C: SceneComponent>(form: BlankForm) -> Result<SceneValue, String> {
    let saved = value::blank::<C::Saved>(form).map_err(|error| error.to_string())?;
    value::capture(&saved).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::test_support::Health;

    #[test]
    fn the_registry_names_the_components_an_entity_holds() {
        let mut registry = SceneRegistry::new();
        registry.register::<Health>();
        let mut world = World::new();
        let healthy = world.spawn((Health(3),));
        let bare = world.spawn(());
        assert_eq!(
            registry.names_of(&world, healthy).collect::<Vec<_>>(),
            ["Health"]
        );
        assert_eq!(registry.names_of(&world, bare).count(), 0);
        world.despawn(healthy).expect("alive");
        assert_eq!(registry.names_of(&world, healthy).count(), 0);
    }
}
