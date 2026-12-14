//! The edits that create and delete the open scene's entities: placing a group, making a new entity, a new light or
//! a new volume, deleting the selection; and the group the selection makes, to copy, duplicate or make a prefab of (ADR 0069).

use fresnel_app::Position;
use fresnel_assets::{BlankForm, Handle, Scene, SceneComponent, SceneRegistry, SceneSpawner};
use fresnel_core::math::Vec3;
use fresnel_ecs::World;

use crate::group::Group;
use crate::history::{Components, Edit, EntityChange};
use crate::new_lights::{self, NewLight};
use crate::new_volumes::NewVolume;
use crate::saved_values::set_point;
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
    create(world, scene, placement.group.all_placed(at, placement.turn))
}

/// What the menus make: an entity holding only a position, a light or a volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NewKind {
    Entity,
    Light(NewLight),
    Volume(NewVolume),
}

/// The edit creating a new entity of `kind` in `scene` of `world`, at `at` on the grid's plane (a light over it,
/// a volume standing on it), numbered after every number the scene ever used, and its number.
///
/// # Errors
///
/// Why it cannot be made: the scene is not open, or the game registered no component it holds.
pub(crate) fn new_of_kind(
    world: &World,
    scene: Handle<Scene>,
    at: Vec3,
    kind: NewKind,
) -> Result<(Edit, u32), String> {
    match kind {
        NewKind::Entity => new_entity(world, scene, at),
        NewKind::Light(light) => new_light(world, scene, at, light),
        NewKind::Volume(volume) => new_volume(world, scene, at, volume),
    }
}

/// The edit creating a new entity in `scene` of `world`, holding only a position at `at`, numbered after every
/// number the scene ever used, and its number.
///
/// # Errors
///
/// Why it cannot be made: the scene is not open, or the game registered no position.
fn new_entity(world: &World, scene: Handle<Scene>, at: Vec3) -> Result<(Edit, u32), String> {
    new_holding(world, scene, Some(at), Vec::new())
}

/// The edit creating a new entity in `scene` of `world`, holding a new `light`, lit, standing
/// [`new_lights::HEIGHT_M`] over `at`, numbered after every number the scene ever used, and its number.
///
/// # Errors
///
/// Why it cannot be made: the scene is not open, or the game registered no position or no such light.
fn new_light(
    world: &World,
    scene: Handle<Scene>,
    at: Vec3,
    light: NewLight,
) -> Result<(Edit, u32), String> {
    let registry = world
        .resource::<SceneRegistry>()
        .ok_or("the game registered no scene component")?;
    let component = light.component_value(registry)?;
    new_holding(
        world,
        scene,
        Some(at + Vec3::Z * new_lights::HEIGHT_M),
        vec![component],
    )
}

/// The edit creating a new entity in `scene` of `world`, holding a new `volume` standing on the ground at `at` (a
/// global one standing nowhere), and its number.
///
/// # Errors
///
/// Why it cannot be made: the scene is not open, or the game registered no position, no look or no fog.
fn new_volume(
    world: &World,
    scene: Handle<Scene>,
    at: Vec3,
    volume: NewVolume,
) -> Result<(Edit, u32), String> {
    let registry = world
        .resource::<SceneRegistry>()
        .ok_or("the game registered no scene component")?;
    let components = volume.components(registry)?;
    let standing = volume.rise_m().map(|rise| at + Vec3::Z * rise);
    new_holding(world, scene, standing, components)
}

/// The edit creating a new entity in `scene` of `world`, holding a position at `at` if any and `others`, and its
/// number.
fn new_holding(
    world: &World,
    scene: Handle<Scene>,
    at: Option<Vec3>,
    others: Components,
) -> Result<(Edit, u32), String> {
    let mut components = Vec::new();
    if let Some(at) = at {
        let mut position = world
            .resource::<SceneRegistry>()
            .and_then(|registry| registry.blank(Position::NAME, BlankForm::Empty))
            .ok_or("the game registered no position")??;
        set_point(&mut position, at);
        components.push((Position::NAME, position));
    }
    components.extend(others);
    let (edit, numbers) = create(world, scene, [components]).ok_or("the scene is not open")?;
    let number = *numbers.first().expect("one entity is created");
    Ok((edit, number))
}

/// The edit creating entities holding `components` in `scene` of `world`, numbered after every number the scene
/// ever used, and their numbers. `None` while the scene is not open.
fn create(
    world: &World,
    scene: Handle<Scene>,
    components: impl IntoIterator<Item = Components>,
) -> Option<(Edit, Vec<u32>)> {
    let first = world.resource::<SceneSpawner>()?.first_unused(scene)?;
    let entities: Vec<EntityChange> = (first..)
        .zip(components)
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
    use fresnel_render::SpotLight;

    use super::*;
    use crate::history::{History, scene_entity};
    use crate::selection::SelectMode;
    use crate::test_support::scene_world;

    const SCENE: &str = "(entities: {1: (Height: 1, Position: (1.0, 1.0, 0.0)), 4: (Height: 4, Position: (2.0, 1.0, 0.0))})";

    #[test]
    fn a_new_entity_holds_only_a_position_under_a_new_number_and_is_undone() {
        let (mut world, scene) = scene_world(SCENE, |registry| {
            registry.register::<Position>();
        });
        let at = Vec3::new(3.0, -2.0, 0.5);
        let (edit, number) = new_entity(&world, scene, at).expect("made");
        assert_eq!(number, 5, "after every number used");
        let mut history = History::default();
        history.record(crate::history::make(&mut world, scene, &edit));
        let entity = scene_entity(&world, scene, number).expect("created");
        assert_eq!(
            world
                .get::<Position>(entity)
                .map(|position| position.current),
            Some(at)
        );
        let registry = world.resource::<SceneRegistry>().expect("registered");
        let names: Vec<_> = registry
            .values_of(&world, entity)
            .expect("read")
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, [Position::NAME], "nothing else");

        history.undo(&mut world, scene);
        assert_eq!(scene_entity(&world, scene, number), None);
    }

    #[test]
    fn a_new_light_stands_over_the_view_s_center_lit() {
        let (mut world, scene) = scene_world(SCENE, |registry| {
            registry.register::<Position>().register::<SpotLight>();
        });
        let (edit, number) = new_light(&world, scene, Vec3::ZERO, NewLight::Spot).expect("made");
        crate::history::make(&mut world, scene, &edit);
        let entity = scene_entity(&world, scene, number).expect("created");
        assert_eq!(
            world
                .get::<Position>(entity)
                .map(|position| position.current),
            Some(Vec3::Z * new_lights::HEIGHT_M)
        );
        let light = world.get::<SpotLight>(entity).expect("a spot");
        assert!(light.intensity_lm > 0.0 && light.range_m > 0.0, "{light:?}");
        assert!(new_light(&world, scene, Vec3::ZERO, NewLight::Area).is_err());
    }

    #[test]
    fn a_new_entity_needs_positions_registered() {
        let (world, scene) = scene_world(SCENE, |_| {});
        assert!(new_entity(&world, scene, Vec3::ZERO).is_err());
    }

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
