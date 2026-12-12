//! The open scene's history: every edit the editor made, as the components it changed, before and after, by entity
//! number (ADR 0067). Undoing an edit gives its components back their values from before; redoing it, from after.
//! The history also knows whether the scene changed since it was last saved.

use fresnel_assets::{SceneValue, ValueStep, remove_component, set_component};
use fresnel_core::warn;
use fresnel_ecs::World;

use crate::scene_entities::SceneEntities;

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

/// An edit asked for: the components it changes, and what it changes if a gesture going on may add to it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Edit {
    pub(crate) changes: Vec<ComponentChange>,
    pub(crate) target: Option<EditTarget>,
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

/// One step of the history: what one edit changed.
#[derive(Debug)]
struct Step {
    changes: Vec<ComponentChange>,
    /// What the edit was changing, if a gesture going on may add to it.
    target: Option<EditTarget>,
}

/// The edits of the open scene, undone and redone in order.
#[derive(Debug)]
pub(crate) struct History {
    steps: Vec<Step>,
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

    /// Records `changes`, already made to the world. If `target` is the target of the last step, and the gesture
    /// that made it goes on, they join it: its values before stay, its values after are theirs. Steps undone are
    /// forgotten.
    pub(crate) fn record(&mut self, changes: Vec<ComponentChange>, target: Option<EditTarget>) {
        if changes.is_empty() {
            return;
        }
        let joins = self.is_open
            && self.done == self.steps.len()
            && target.is_some()
            && self.steps.last().is_some_and(|last| last.target == target);
        self.is_open = target.is_some();
        if joins && let Some(last) = self.steps.last_mut() {
            merge(&mut last.changes, changes);
            return;
        }
        self.steps.truncate(self.done);
        if self.saved_at.is_some_and(|saved_at| saved_at > self.done) {
            self.saved_at = None;
        }
        self.steps.push(Step { changes, target });
        self.done = self.steps.len();
    }

    /// The gesture going on ended: the next edit makes a step of its own.
    pub(crate) fn end_gesture(&mut self) {
        self.is_open = false;
    }

    /// Undoes the last step applied, in `world`, whose scene's entities are `entities`; returns whether there was one.
    pub(crate) fn undo(&mut self, world: &mut World, entities: &SceneEntities) -> bool {
        if !self.can_undo() {
            return false;
        }
        self.is_open = false;
        self.done -= 1;
        apply(
            world,
            entities,
            self.steps[self.done].changes.iter().rev(),
            Side::Before,
        );
        true
    }

    /// Redoes the first step undone, in `world`, whose scene's entities are `entities`; returns whether there was one.
    pub(crate) fn redo(&mut self, world: &mut World, entities: &SceneEntities) -> bool {
        if !self.can_redo() {
            return false;
        }
        self.is_open = false;
        apply(
            world,
            entities,
            self.steps[self.done].changes.iter(),
            Side::After,
        );
        self.done += 1;
        true
    }

    /// Makes the edits not saved again, in `world` whose scene's entities are `entities`: its file just reloaded,
    /// as it was last saved, or as changed by another tool. Edits made since the last save would otherwise be lost.
    pub(crate) fn reapply_unsaved(&self, world: &mut World, entities: &SceneEntities) {
        let Some(saved_at) = self.saved_at else {
            warn!(
                "the scene's file reloaded: edits undone past its last save are not applied again"
            );
            return;
        };
        if saved_at <= self.done {
            let steps = &self.steps[saved_at..self.done];
            let changes = steps.iter().flat_map(|step| step.changes.iter());
            apply(world, entities, changes, Side::After);
        } else {
            let steps = &self.steps[self.done..saved_at];
            let changes = steps
                .iter()
                .rev()
                .flat_map(|step| step.changes.iter().rev());
            apply(world, entities, changes, Side::Before);
        }
    }
}

/// Which value of a change to give the components.
#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

/// Gives each component of `changes`, in order, its value on `side`, in `world` whose scene's entities are
/// `entities`. A change that cannot be made (its entity gone, changed by hand) is logged and skipped.
fn apply<'a>(
    world: &mut World,
    entities: &SceneEntities,
    changes: impl Iterator<Item = &'a ComponentChange>,
    side: Side,
) {
    for change in changes {
        let Some(entity) = entities.entity(change.number) else {
            warn!(
                "cannot change `{}` of entity {}: the scene has no such entity",
                change.component, change.number
            );
            continue;
        };
        let value = match side {
            Side::Before => &change.before,
            Side::After => &change.after,
        };
        let result = match value {
            Some(value) => set_component(world, entity, change.component, value),
            None => remove_component(world, entity, change.component),
        };
        if let Err(problem) = result {
            warn!(
                "cannot change `{}` of entity {}: {problem}",
                change.component, change.number
            );
        }
    }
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
    use fresnel_assets::{
        Number, SaveProblem, SceneComponent, SceneLoadContext, SceneRegistry, SceneSaveContext,
    };
    use fresnel_ecs::Component;

    use super::*;

    /// A component written as a number: `Height: 3`.
    #[derive(Debug, PartialEq)]
    struct Height(u32);
    impl Component for Height {}

    impl SceneComponent for Height {
        const NAME: &'static str = "Height";
        type Saved = u32;

        fn from_saved(saved: u32, _: &mut SceneLoadContext<'_>) -> Self {
            Self(saved)
        }

        fn to_saved(&self, _: &SceneSaveContext<'_>) -> Result<u32, SaveProblem> {
            Ok(self.0)
        }
    }

    fn height(value: u32) -> Option<SceneValue> {
        Some(SceneValue::Number(Number::U32(value)))
    }

    fn change(before: Option<SceneValue>, after: Option<SceneValue>) -> Vec<ComponentChange> {
        vec![ComponentChange {
            number: 1,
            component: Height::NAME,
            before,
            after,
        }]
    }

    fn target() -> Option<EditTarget> {
        Some(EditTarget {
            numbers: vec![1],
            component: Height::NAME,
            path: Vec::new(),
        })
    }

    /// A world holding entity 1 of a scene, with a height of `value`.
    fn world(value: u32) -> (World, SceneEntities) {
        let mut registry = SceneRegistry::new();
        registry.register::<Height>();
        let mut world = World::new();
        world.insert_resource(registry);
        let entity = world.spawn((Height(value),));
        (world, SceneEntities::from_numbered(vec![(1, entity)]))
    }

    fn height_of<'a>(world: &'a World, entities: &SceneEntities) -> Option<&'a Height> {
        world.get::<Height>(entities.entity(1).expect("numbered"))
    }

    #[test]
    fn edits_are_undone_and_redone_in_order() {
        let (mut world, entities) = world(3);
        let mut history = History::default();
        assert!(!history.is_dirty());
        // Each edit is made to the world first, then recorded.
        history.record(change(height(3), height(5)), None);
        history.record(change(height(5), None), None);
        let entity = entities.entity(1).expect("numbered");
        world.remove::<Height>(entity).expect("alive");
        assert!(history.is_dirty());

        assert!(history.undo(&mut world, &entities));
        assert_eq!(height_of(&world, &entities), Some(&Height(5)));
        assert!(history.undo(&mut world, &entities));
        assert_eq!(height_of(&world, &entities), Some(&Height(3)));
        assert!(!history.is_dirty(), "back as opened");
        assert!(!history.undo(&mut world, &entities));

        assert!(history.redo(&mut world, &entities));
        assert!(history.redo(&mut world, &entities));
        assert_eq!(height_of(&world, &entities), None);
        assert!(!history.redo(&mut world, &entities));
    }

    #[test]
    fn a_gesture_makes_one_step_until_it_ends() {
        let (mut world, entities) = world(3);
        let mut history = History::default();
        history.record(change(height(3), height(4)), target());
        history.record(change(height(4), height(5)), target());
        history.end_gesture();
        history.record(change(height(5), height(6)), target());
        world
            .insert(entities.entity(1).expect("numbered"), Height(6))
            .expect("alive");

        assert!(history.undo(&mut world, &entities));
        assert_eq!(height_of(&world, &entities), Some(&Height(5)));
        assert!(history.undo(&mut world, &entities));
        assert_eq!(
            height_of(&world, &entities),
            Some(&Height(3)),
            "4 and 5 were one gesture"
        );
    }

    #[test]
    fn the_saved_state_is_known_until_lost() {
        let (mut world, entities) = world(3);
        let mut history = History::default();
        history.record(change(height(3), height(4)), None);
        history.mark_saved();
        assert!(!history.is_dirty());
        history.undo(&mut world, &entities);
        assert!(history.is_dirty());
        history.redo(&mut world, &entities);
        assert!(!history.is_dirty(), "back as saved");
        history.undo(&mut world, &entities);
        history.record(change(height(3), height(9)), None);
        assert!(history.is_dirty());
        history.undo(&mut world, &entities);
        assert!(
            history.is_dirty(),
            "the saved state was undone, then replaced"
        );
    }

    #[test]
    fn edits_not_saved_are_made_again_after_the_file_reloads() {
        let (mut world, entities) = world(3);
        let mut history = History::default();
        history.record(change(height(3), height(4)), None);
        history.mark_saved();
        history.record(change(height(4), height(7)), None);
        // The file, saved at 4, reloads.
        world
            .insert(entities.entity(1).expect("numbered"), Height(4))
            .expect("alive");
        history.reapply_unsaved(&mut world, &entities);
        assert_eq!(height_of(&world, &entities), Some(&Height(7)));

        history.undo(&mut world, &entities);
        history.undo(&mut world, &entities);
        world
            .insert(entities.entity(1).expect("numbered"), Height(4))
            .expect("alive");
        history.reapply_unsaved(&mut world, &entities);
        assert_eq!(
            height_of(&world, &entities),
            Some(&Height(3)),
            "undone past the save"
        );
    }
}
