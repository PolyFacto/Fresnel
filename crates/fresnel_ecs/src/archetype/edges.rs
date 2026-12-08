//! Edges of the archetype graph: the cached moves from one archetype to another.

use std::collections::HashMap;

use super::ArchetypeId;
use crate::component::ComponentId;

/// A change of an entity's component set by one component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Transition {
    Insert,
    Remove,
}

impl Transition {
    /// The transition that undoes this one.
    pub(crate) fn reverse(self) -> Self {
        match self {
            Self::Insert => Self::Remove,
            Self::Remove => Self::Insert,
        }
    }
}

/// The archetypes reached from one archetype by inserting or removing a component, as far as they are known.
#[derive(Default)]
pub(super) struct Edges {
    insert: HashMap<ComponentId, ArchetypeId>,
    remove: HashMap<ComponentId, ArchetypeId>,
}

impl Edges {
    /// The archetype reached through `transition` of `component`, if known.
    pub(super) fn get(
        &self,
        transition: Transition,
        component: ComponentId,
    ) -> Option<ArchetypeId> {
        self.map(transition).get(&component).copied()
    }

    /// Records that `transition` of `component` leads to `target`.
    pub(super) fn set(
        &mut self,
        transition: Transition,
        component: ComponentId,
        target: ArchetypeId,
    ) {
        let map = match transition {
            Transition::Insert => &mut self.insert,
            Transition::Remove => &mut self.remove,
        };
        map.insert(component, target);
    }

    fn map(&self, transition: Transition) -> &HashMap<ComponentId, ArchetypeId> {
        match transition {
            Transition::Insert => &self.insert,
            Transition::Remove => &self.remove,
        }
    }
}
