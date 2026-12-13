//! The open scene's history: every edit the editor made, as the components it changed, before and after, and the
//! entities it created or deleted, by entity number (ADR 0067). Undoing an edit gives its components back their
//! values from before, and its entities their existence; redoing it, from after. The history also knows whether
//! the scene changed since it was last saved.

use fresnel_assets::{
    Handle, Scene, SceneRegistry, SceneSpawner, SceneValue, ValueStep, despawn_scene_entity,
    remove_component, set_component, spawn_scene_entity,
};
use fresnel_core::warn;
use fresnel_ecs::{Entity, World};

use crate::references::{Move, rewrite_value};

/// A component of an entity changed by an edit: its saved form's value before and after, `None` where the entity
/// did not hold it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ComponentChange {
    /// The entity's number in the scene file.
    pub(crate) number: u32,
    /// The component's scene name.
    pub(crate) component: &'static str,
    pub(crate) before: Option<SceneValue>,
    pub(crate) after: Option<SceneValue>,
}

/// An entity's components by name, each as its saved form's value.
pub(crate) type Components = Vec<(&'static str, SceneValue)>;

/// An entity created or deleted by an edit: its components before and after, `None` where it did not exist.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EntityChange {
    /// The entity's number in the scene file.
    pub(crate) number: u32,
    pub(crate) before: Option<Components>,
    pub(crate) after: Option<Components>,
}

/// An edit asked for: the entities it creates or deletes, the components it changes, and what it changes if a
/// gesture going on may add to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Edit {
    pub(crate) entities: Vec<EntityChange>,
    pub(crate) changes: Vec<ComponentChange>,
    pub(crate) target: Option<EditTarget>,
}

impl Edit {
    /// An edit changing components only: `changes`, made by a gesture going on if `target` is given.
    pub(crate) fn components(changes: Vec<ComponentChange>, target: Option<EditTarget>) -> Self {
        Self {
            entities: Vec::new(),
            changes,
            target,
        }
    }

    fn is_empty(&self) -> bool {
        self.entities.is_empty() && self.changes.is_empty()
    }
}

/// What an edit going on changes, continuously: a value dragged, a color picked. Successive changes of the same
/// target make one step of the history, until the gesture ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EditTarget {
    /// The entities changed, by number.
    pub(crate) numbers: Vec<u32>,
    pub(crate) component: &'static str,
    /// Where the value changed lies in the component's.
    pub(crate) path: Vec<ValueStep>,
}

/// The edits of the open scene, undone and redone in order.
#[derive(Debug)]
pub(crate) struct History {
    /// What each step changed. Their targets tell whether a gesture going on may add to them.
    steps: Vec<Edit>,
    /// How many steps are applied: those after are undone, waiting to be redone.
    done: usize,
    /// How many steps were applied when the scene was last saved or opened; `None` if that state was lost (an
    /// edit made after undoing past it).
    saved_at: Option<usize>,
    /// Whether the last step may still grow: the gesture that made it goes on.
    is_open: bool,
}

impl Default for History {
    fn default() -> Self {
        Self {
            steps: Vec::new(),
            done: 0,
            saved_at: Some(0),
            is_open: false,
        }
    }
}

impl History {
    /// Forgets every edit: the scene is as its file says.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Whether the scene changed since it was last saved or opened.
    pub(crate) fn is_dirty(&self) -> bool {
        self.saved_at != Some(self.done)
    }

    /// The scene was saved as it is now.
    pub(crate) fn mark_saved(&mut self) {
        self.saved_at = Some(self.done);
        self.is_open = false;
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.done > 0
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.done < self.steps.len()
    }

    /// Records `edit`, already made to the world. If its target is the target of the last step, and the gesture
    /// that made it goes on, it joins it: its values before stay, its values after are the edit's. Steps undone
    /// are forgotten.
    pub(crate) fn record(&mut self, edit: Edit) {
        if edit.is_empty() {
            return;
        }
        let joins = self.is_open
            && self.done == self.steps.len()
            && edit.target.is_some()
            && edit.entities.is_empty()
            && self
                .steps
                .last()
                .is_some_and(|last| last.target == edit.target);
        self.is_open = edit.target.is_some();
        if joins && let Some(last) = self.steps.last_mut() {
            merge(&mut last.changes, edit.changes);
            return;
        }
        self.steps.truncate(self.done);
        if self.saved_at.is_some_and(|saved_at| saved_at > self.done) {
            self.saved_at = None;
        }
        self.steps.push(edit);
        self.done = self.steps.len();
    }

    /// The gesture going on ended: the next edit makes a step of its own.
    pub(crate) fn end_gesture(&mut self) {
        self.is_open = false;
    }

    /// Undoes the last step applied, in `world`, to the entities of `scene`; returns whether there was one.
    pub(crate) fn undo(&mut self, world: &mut World, scene: Handle<Scene>) -> bool {
        if !self.can_undo() {
            return false;
        }
        self.is_open = false;
        self.done -= 1;
        undo_step(world, scene, &self.steps[self.done]);
        true
    }

    /// Redoes the first step undone, in `world`, to the entities of `scene`; returns whether there was one.
    pub(crate) fn redo(&mut self, world: &mut World, scene: Handle<Scene>) -> bool {
        if !self.can_redo() {
            return false;
        }
        self.is_open = false;
        make(world, scene, &self.steps[self.done]);
        self.done += 1;
        true
    }

    /// Follows `moves` of entries of the content, made in order: each value of every step naming a path moved, or a
    /// path inside one, names where it went, so that undoing and redoing give the new paths.
    pub(crate) fn follow_moves(&mut self, moves: &[Move]) {
        for step in &mut self.steps {
            for change in &mut step.changes {
                for value in change.before.iter_mut().chain(change.after.iter_mut()) {
                    rewrite_value(value, moves);
                }
            }
            for change in &mut step.entities {
                for components in change.before.iter_mut().chain(change.after.iter_mut()) {
                    for (_, value) in components {
                        rewrite_value(value, moves);
                    }
                }
            }
        }
    }

    /// Makes the edits not saved again, in `world`, to the entities of `scene`: its file just reloaded, as it was
    /// last saved, or as changed by another tool. Edits made since the last save would otherwise be lost.
    pub(crate) fn reapply_unsaved(&self, world: &mut World, scene: Handle<Scene>) {
        let Some(saved_at) = self.saved_at else {
            warn!(
                "the scene's file reloaded: edits undone past its last save are not applied again"
            );
            return;
        };
        if saved_at <= self.done {
            for step in &self.steps[saved_at..self.done] {
                make(world, scene, step);
            }
        } else {
            for step in self.steps[self.done..saved_at].iter().rev() {
                undo_step(world, scene, step);
            }
        }
    }
}

/// Which value of a change to give the components.
#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

/// Makes `edit` in `world`, to the entities of `scene`: its entities first, then its components. A change that
/// cannot be made (its entity gone, changed by hand) is logged and left out of what is returned: the edit as made.
pub(crate) fn make(world: &mut World, scene: Handle<Scene>, edit: &Edit) -> Edit {
    let entities = edit
        .entities
        .iter()
        .filter(|change| apply_entity(world, scene, change, Side::After))
        .cloned()
        .collect();
    let changes = edit
        .changes
        .iter()
        .filter(|change| apply_component(world, scene, change, Side::After))
        .cloned()
        .collect();
    Edit {
        entities,
        changes,
        target: edit.target.clone(),
    }
}

/// Undoes `edit` in `world`, to the entities of `scene`: its components first, then its entities, each in the
/// reverse order.
fn undo_step(world: &mut World, scene: Handle<Scene>, edit: &Edit) {
    for change in edit.changes.iter().rev() {
        apply_component(world, scene, change, Side::Before);
    }
    for change in edit.entities.iter().rev() {
        apply_entity(world, scene, change, Side::Before);
    }
}

/// The live entity numbered `number` of `scene` in `world`.
pub(crate) fn scene_entity(world: &World, scene: Handle<Scene>, number: u32) -> Option<Entity> {
    world
        .resource::<SceneSpawner>()?
        .entity(scene, number)
        .filter(|&entity| world.is_alive(entity))
}

/// Gives the component of `change`, in `world`, its value on `side`; returns whether it could. A change that cannot
/// be made is logged.
fn apply_component(
    world: &mut World,
    scene: Handle<Scene>,
    change: &ComponentChange,
    side: Side,
) -> bool {
    let Some(entity) = scene_entity(world, scene, change.number) else {
        warn!(
            "cannot change `{}` of entity {}: the scene has no such entity",
            change.component, change.number
        );
        return false;
    };
    let value = match side {
        Side::Before => &change.before,
        Side::After => &change.after,
    };
    let result = match value {
        Some(value) => set_component(world, entity, change.component, value),
        None => remove_component(world, entity, change.component),
    };
    if let Err(problem) = &result {
        warn!(
            "cannot change `{}` of entity {}: {problem}",
            change.component, change.number
        );
    }
    result.is_ok()
}

/// Makes the entity of `change`, in `world`, as it is on `side`: deleted, or holding exactly its components there,
/// created if it does not exist; returns whether it could. A component that cannot be given is logged.
fn apply_entity(
    world: &mut World,
    scene: Handle<Scene>,
    change: &EntityChange,
    side: Side,
) -> bool {
    let components = match side {
        Side::Before => &change.before,
        Side::After => &change.after,
    };
    let Some(components) = components else {
        despawn_scene_entity(world, scene, change.number);
        return true;
    };
    let entity = match scene_entity(world, scene, change.number) {
        Some(entity) => entity,
        None => match spawn_scene_entity(world, scene, change.number) {
            Some(entity) => entity,
            None => {
                warn!(
                    "cannot create entity {}: the scene is not open",
                    change.number
                );
                return false;
            }
        },
    };
    let held: Vec<&'static str> = world
        .resource::<SceneRegistry>()
        .map(|registry| registry.names_of(world, entity).collect())
        .unwrap_or_default();
    for name in held {
        if !components.iter().any(|(component, _)| *component == name) {
            // Registered and held: removing it cannot fail.
            let _ = remove_component(world, entity, name);
        }
    }
    for (component, value) in components {
        if let Err(problem) = set_component(world, entity, component, value) {
            warn!(
                "cannot give entity {} `{component}`: {problem}",
                change.number
            );
        }
    }
    true
}

/// Adds `changes` to `step`'s: a component the step changed already keeps its value before and takes the new value
/// after.
fn merge(step: &mut Vec<ComponentChange>, changes: Vec<ComponentChange>) {
    for change in changes {
        match step
            .iter_mut()
            .find(|old| old.number == change.number && old.component == change.component)
        {
            Some(old) => old.after = change.after,
            None => step.push(change),
        }
    }
}

#[cfg(test)]
mod tests {
    use fresnel_assets::{Number, SceneComponent};

    use super::*;
    use crate::test_support::{Height, scene_world};

    fn height(value: u32) -> Option<SceneValue> {
        Some(SceneValue::Number(Number::U32(value)))
    }

    fn change(before: Option<SceneValue>, after: Option<SceneValue>) -> Edit {
        change_target(before, after, None)
    }

    fn change_target(
        before: Option<SceneValue>,
        after: Option<SceneValue>,
        target: Option<EditTarget>,
    ) -> Edit {
        let change = ComponentChange {
            number: 1,
            component: Height::NAME,
            before,
            after,
        };
        Edit::components(vec![change], target)
    }

    fn target() -> Option<EditTarget> {
        Some(EditTarget {
            numbers: vec![1],
            component: Height::NAME,
            path: Vec::new(),
        })
    }

    /// A world holding entity 1 of a scene, with a height of `value`.
    fn world(value: u32) -> (World, Handle<Scene>) {
        scene_world(&format!("(entities: {{1: (Height: {value})}})"), |_| {})
    }

    fn height_of(world: &World, scene: Handle<Scene>, number: u32) -> Option<&Height> {
        world.get::<Height>(scene_entity(world, scene, number)?)
    }

    fn set_height(world: &mut World, scene: Handle<Scene>, value: u32) {
        let entity = scene_entity(world, scene, 1).expect("numbered");
        world.insert(entity, Height(value)).expect("alive");
    }

    #[test]
    fn edits_are_undone_and_redone_in_order() {
        let (mut world, scene) = world(3);
        let mut history = History::default();
        assert!(!history.is_dirty());
        // Each edit is made to the world first, then recorded.
        history.record(make(&mut world, scene, &change(height(3), height(5))));
        history.record(make(&mut world, scene, &change(height(5), None)));
        assert!(history.is_dirty());
        assert_eq!(height_of(&world, scene, 1), None);

        assert!(history.undo(&mut world, scene));
        assert_eq!(height_of(&world, scene, 1), Some(&Height(5)));
        assert!(history.undo(&mut world, scene));
        assert_eq!(height_of(&world, scene, 1), Some(&Height(3)));
        assert!(!history.is_dirty(), "back as opened");
        assert!(!history.undo(&mut world, scene));

        assert!(history.redo(&mut world, scene));
        assert!(history.redo(&mut world, scene));
        assert_eq!(height_of(&world, scene, 1), None);
        assert!(!history.redo(&mut world, scene));
    }

    #[test]
    fn a_gesture_makes_one_step_until_it_ends() {
        let (mut world, scene) = world(3);
        let mut history = History::default();
        history.record(change_target(height(3), height(4), target()));
        history.record(change_target(height(4), height(5), target()));
        history.end_gesture();
        history.record(change_target(height(5), height(6), target()));
        set_height(&mut world, scene, 6);

        assert!(history.undo(&mut world, scene));
        assert_eq!(height_of(&world, scene, 1), Some(&Height(5)));
        assert!(history.undo(&mut world, scene));
        assert_eq!(
            height_of(&world, scene, 1),
            Some(&Height(3)),
            "4 and 5 were one gesture"
        );
    }

    #[test]
    fn the_saved_state_is_known_until_lost() {
        let (mut world, scene) = world(3);
        let mut history = History::default();
        history.record(change(height(3), height(4)));
        history.mark_saved();
        assert!(!history.is_dirty());
        history.undo(&mut world, scene);
        assert!(history.is_dirty());
        history.redo(&mut world, scene);
        assert!(!history.is_dirty(), "back as saved");
        history.undo(&mut world, scene);
        history.record(change(height(3), height(9)));
        assert!(history.is_dirty());
        history.undo(&mut world, scene);
        assert!(
            history.is_dirty(),
            "the saved state was undone, then replaced"
        );
    }

    #[test]
    fn edits_not_saved_are_made_again_after_the_file_reloads() {
        let (mut world, scene) = world(3);
        let mut history = History::default();
        history.record(change(height(3), height(4)));
        history.mark_saved();
        history.record(change(height(4), height(7)));
        // The file, saved at 4, reloads.
        set_height(&mut world, scene, 4);
        history.reapply_unsaved(&mut world, scene);
        assert_eq!(height_of(&world, scene, 1), Some(&Height(7)));

        history.undo(&mut world, scene);
        history.undo(&mut world, scene);
        set_height(&mut world, scene, 4);
        history.reapply_unsaved(&mut world, scene);
        assert_eq!(
            height_of(&world, scene, 1),
            Some(&Height(3)),
            "undone past the save"
        );
    }

    #[test]
    fn entities_created_and_deleted_are_undone_and_redone() {
        let (mut world, scene) = world(3);
        let mut history = History::default();
        let tall = vec![(Height::NAME, SceneValue::Number(Number::U32(8)))];
        let create = Edit {
            entities: vec![EntityChange {
                number: 2,
                before: None,
                after: Some(tall.clone()),
            }],
            ..Edit::default()
        };
        history.record(make(&mut world, scene, &create));
        assert_eq!(height_of(&world, scene, 2), Some(&Height(8)));
        let delete = Edit {
            entities: vec![EntityChange {
                number: 2,
                before: Some(tall),
                after: None,
            }],
            ..Edit::default()
        };
        history.record(make(&mut world, scene, &delete));
        assert_eq!(scene_entity(&world, scene, 2), None);

        history.undo(&mut world, scene);
        assert_eq!(height_of(&world, scene, 2), Some(&Height(8)), "back");
        history.undo(&mut world, scene);
        assert_eq!(scene_entity(&world, scene, 2), None, "never created");
        history.redo(&mut world, scene);
        assert_eq!(height_of(&world, scene, 2), Some(&Height(8)), "made again");
        let spawner = world.resource::<SceneSpawner>().expect("inserted");
        assert_eq!(
            spawner.first_unused(scene),
            Some(3),
            "2 is never given again"
        );
    }

    #[test]
    fn values_of_the_history_follow_the_content_s_moves() {
        let text = |path: &str| Some(SceneValue::String(path.to_owned()));
        let mut history = History::default();
        history.record(Edit::components(
            vec![ComponentChange {
                number: 1,
                component: "Script",
                before: text("scripts/old.luau"),
                after: text("scripts/rules.luau"),
            }],
            None,
        ));
        let path = |text: &str| fresnel_assets::VirtualPath::new(text).expect("a path");
        history.follow_moves(&[(path("scripts"), path("game/scripts"))]);
        let change = &history.steps[0].changes[0];
        assert_eq!(change.before, text("game/scripts/old.luau"));
        assert_eq!(change.after, text("game/scripts/rules.luau"));
    }

    #[test]
    fn a_change_that_cannot_be_made_is_left_out() {
        let (mut world, scene) = world(3);
        let mut edit = change(height(3), height(4));
        edit.changes[0].number = 9;
        assert!(make(&mut world, scene, &edit).is_empty());
    }
}
