//! The edits that create and delete the open scene's entities: placing a group, deleting the selection; and the
//! group the selection makes, to copy, duplicate or make a prefab of (ADR 0069).

use fresnel_assets::{Handle, Scene, SceneRegistry, SceneSpawner};
use fresnel_ecs::World;

use crate::group::Group;
use crate::history::{Edit, EntityChange};
use crate::scene_entities::SceneEntities;
use crate::scene_view::Placement;
use crate::selection::Selection;

/// The edit creating the entities of `placement` where it stands, in `scene` of `world`, numbered after every
/// number the scene ever used, and their numbers. `None` while it stands nowhere, or the scene is not open.
pub(crate) fn place(
    world: &World,
    scene: Handle<Scene>,
    placement: &Placement,
) -> Option<(Edit, Vec<u32>)> {
    let at = placement.at?;
    let first = world.resource::<SceneSpawner>()?.first_unused(scene)?;
    let entities: Vec<EntityChange> = (first..)
        .zip(placement.group.all_placed(at, placement.turn))
        .map(|(number, components)| EntityChange {
            number,
            before: None,
            after: Some(components),
        })
        .collect();
    let numbers = entities.iter().map(|change| change.number).collect();
    Some((
        Edit {
            entities,
            ..Edit::default()
        },
        numbers,
    ))
}

/// The edit deleting the selected entities of `selection`, among `entities` of `world`.
///
/// # Errors
///
/// Why a component of theirs cannot be kept to be undone: one holding an asset made in code.
pub(crate) fn delete(
    world: &World,
    entities: &SceneEntities,
    selection: &Selection,
) -> Result<Edit, String> {
    let Some(registry) = world.resource::<SceneRegistry>() else {
        return Ok(Edit::default());
    };
    let entities = selection
        .numbers()
        .filter_map(|number| Some((number, entities.entity(number)?)))
        .map(|(number, entity)| {
            let components = registry
                .values_of(world, entity)
                .map_err(|(name, problem)| format!("entity {number}, `{name}`: {problem}"))?;
            Ok(EntityChange {
                number,
                before: Some(components),
                after: None,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Edit {
        entities,
        ..Edit::default()
    })
}

/// The group of the selected entities of `selection`, among `entities` of `world`, by number: `None` if nothing
/// is selected.
///
/// # Errors
///
/// Why a component of theirs cannot be copied: one holding an asset made in code.
pub(crate) fn selected_group(
    world: &World,
    entities: &SceneEntities,
    selection: &Selection,
) -> Result<Option<Group>, String> {
    let selected: Vec<_> = selection
        .numbers()
        .filter_map(|number| entities.entity(number))
        .collect();
    let Some(registry) = world.resource::<SceneRegistry>() else {
        return Ok(None);
    };
    if selected.is_empty() {
        return Ok(None);
    }
    Group::of_entities(world, registry, &selected).map(Some)
}

#[cfg(test)]
mod tests {
    use fresnel_app::Position;
    use fresnel_core::math::Vec3;

    use super::*;
    use crate::history::{History, scene_entity};
    use crate::selection::SelectMode;
    use crate::test_support::scene_world;

    const SCENE: &str = "(entities: {1: (Height: 1, Position: (1.0, 1.0, 0.0)), 4: (Height: 4, Position: (2.0, 1.0, 0.0))})";

    #[test]
    fn a_selection_copied_and_placed_makes_new_numbers_and_deleting_it_is_undone() {
        let (mut world, scene) = scene_world(SCENE, |registry| {
            registry.register::<Position>();
        });
        let mut entities = SceneEntities::default();
        entities.gather(&world, Some(scene));
        let mut selection = Selection::default();
        selection.apply(SelectMode::Replace, [1, 4]);
        let group = selected_group(&world, &entities, &selection)
            .expect("copied")
            .expect("something selected");
        let mut placement = Placement::new(group, "copy".to_owned());
        placement.at = Some(Vec3::new(5.0, 5.0, 0.0));
        let (edit, numbers) = place(&world, scene, &placement).expect("it stands somewhere");
        assert_eq!(numbers, [5, 6], "after every number used");
        let mut history = History::default();
        history.record(crate::history::make(&mut world, scene, &edit));
        let sixth = scene_entity(&world, scene, 6).expect("created");
        assert_eq!(
            world
                .get::<Position>(sixth)
                .map(|position| position.current),
            Some(Vec3::new(6.0, 5.0, 0.0)),
            "beside the fifth, as 4 was beside 1"
        );

        entities.gather(&world, Some(scene));
        selection.apply(SelectMode::Replace, [1, 6]);
        let delete = delete(&world, &entities, &selection).expect("kept");
        history.record(crate::history::make(&mut world, scene, &delete));
        assert_eq!(scene_entity(&world, scene, 1), None);
        assert_eq!(scene_entity(&world, scene, 6), None);
        history.undo(&mut world, scene);
        let first = scene_entity(&world, scene, 1).expect("back");
        assert_eq!(
            world
                .get::<Position>(first)
                .map(|position| position.current),
            Some(Vec3::ONE.with_z(0.0))
        );
    }
}
