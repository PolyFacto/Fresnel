//! Changing an entity's scene components by name, from their saved form's value: what the editor does without
//! knowing the components' types.

use std::fmt::{self, Display};

use fresnel_ecs::{Entity, World};

use super::registry::{Registration, SceneRegistry};
use super::save::component_ron;
use super::value::SceneValue;
use crate::VirtualFileSystem;

/// Why a component cannot be changed by name.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ComponentProblem {
    /// No component is registered under the name in the world's [`SceneRegistry`].
    UnknownComponent {
        /// The name asked for.
        name: String,
    },
    /// The entity is not alive.
    EntityNotAlive,
    /// The value is not one of the component's saved form: a field it does not have, a value of the wrong type,
    /// a value its checks refuse.
    InvalidValue {
        /// What is wrong.
        message: String,
    },
}

impl Display for ComponentProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownComponent { name } => write!(f, "no scene component is named `{name}`"),
            Self::EntityNotAlive => write!(f, "the entity is not alive"),
            Self::InvalidValue { message } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for ComponentProblem {}

/// Gives `entity` of `world` the component registered under `name` in the world's [`SceneRegistry`], made from
/// `value`, its saved form's value, as a scene file holding it would: the assets it names start loading. A
/// component the entity holds is replaced.
///
/// # Errors
///
/// [`ComponentProblem`] if no component is registered under `name`, the entity is not alive, or `value` is not one
/// of the component's saved form: the world is then unchanged.
pub fn set_component(
    world: &mut World,
    entity: Entity,
    name: &str,
    value: &SceneValue,
) -> Result<(), ComponentProblem> {
    let registration = registration(world, entity, name)?;
    let invalid = |message: String| ComponentProblem::InvalidValue { message };
    let ron = component_ron(value).map_err(|problem| invalid(problem.to_string()))?;
    let saved = (registration.read)(&ron).map_err(|error| invalid(error.code.to_string()))?;
    let files = world.remove_resource::<VirtualFileSystem>();
    let no_content = VirtualFileSystem::new();
    (registration.insert)(saved, world, files.as_ref().unwrap_or(&no_content), entity);
    if let Some(files) = files {
        world.insert_resource(files);
    }
    Ok(())
}

/// Takes the component registered under `name` in the world's [`SceneRegistry`] away from `entity` of `world`;
/// nothing happens if it holds none.
///
/// # Errors
///
/// [`ComponentProblem`] if no component is registered under `name`, or the entity is not alive.
pub fn remove_component(
    world: &mut World,
    entity: Entity,
    name: &str,
) -> Result<(), ComponentProblem> {
    let registration = registration(world, entity, name)?;
    (registration.remove)(world, entity);
    Ok(())
}

/// The registration of the component `name`, if `entity` is alive.
fn registration(
    world: &World,
    entity: Entity,
    name: &str,
) -> Result<Registration, ComponentProblem> {
    let registration = world
        .resource::<SceneRegistry>()
        .and_then(|registry| registry.get(name))
        .copied()
        .ok_or_else(|| ComponentProblem::UnknownComponent {
            name: name.to_owned(),
        })?;
    if world.is_alive(entity) {
        Ok(registration)
    } else {
        Err(ComponentProblem::EntityNotAlive)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::test_support::Health;
    use crate::scene::value::{BlankForm, Number};

    fn world() -> World {
        let mut registry = SceneRegistry::new();
        registry.register::<Health>();
        let mut world = World::new();
        world.insert_resource(registry);
        world
    }

    #[test]
    fn components_are_read_set_and_removed_by_name() {
        let mut world = world();
        let entity = world.spawn((Health(3),));
        let registry = world.resource::<SceneRegistry>().expect("registered");
        assert_eq!(registry.names().collect::<Vec<_>>(), ["Health"]);
        assert_eq!(
            registry.value(&world, entity, "Health"),
            Some(Ok(SceneValue::Number(Number::U32(3))))
        );
        assert_eq!(
            registry.blank("Health", BlankForm::Empty),
            Some(Ok(SceneValue::Number(Number::U32(0))))
        );
        assert_eq!(registry.value(&world, entity, "Mana"), None);

        set_component(
            &mut world,
            entity,
            "Health",
            &SceneValue::Number(Number::U32(7)),
        )
        .expect("a number is a health");
        assert_eq!(world.get::<Health>(entity), Some(&Health(7)));

        remove_component(&mut world, entity, "Health").expect("registered");
        assert_eq!(world.get::<Health>(entity), None);
        remove_component(&mut world, entity, "Health").expect("removing nothing is fine");
    }

    #[test]
    fn a_change_that_cannot_be_made_leaves_the_world_as_it_was() {
        let mut world = world();
        let entity = world.spawn((Health(3),));
        let text = SceneValue::String("full".to_owned());
        assert!(matches!(
            set_component(&mut world, entity, "Health", &text),
            Err(ComponentProblem::InvalidValue { .. })
        ));
        assert_eq!(
            set_component(&mut world, entity, "Mana", &text),
            Err(ComponentProblem::UnknownComponent {
                name: "Mana".to_owned()
            })
        );
        assert_eq!(world.get::<Health>(entity), Some(&Health(3)));
        world.despawn(entity).expect("alive");
        assert_eq!(
            remove_component(&mut world, entity, "Health"),
            Err(ComponentProblem::EntityNotAlive)
        );
    }
}
