//! What the developer selected: entities of the open scene, by their number in its file, so that a selection
//! survives the scene's reloads and saves. The scene view and the entity list share it.

use std::collections::BTreeSet;

use egui::Modifiers;

/// How picked entities change the selection, from the keys held while picking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SelectMode {
    /// They become the selection: no key held.
    Replace,
    /// They join it: Shift held.
    Add,
    /// Those selected leave it, the others join it: Ctrl held (Cmd on a Mac).
    Toggle,
}

impl SelectMode {
    /// The mode of the keys `modifiers` holds: Ctrl first, then Shift.
    pub(crate) fn of(modifiers: Modifiers) -> Self {
        if modifiers.command {
            Self::Toggle
        } else if modifiers.shift {
            Self::Add
        } else {
            Self::Replace
        }
    }
}

/// The selected entities of the open scene, by number.
#[derive(Debug, Default)]
pub(crate) struct Selection {
    numbers: BTreeSet<u32>,
    /// The entity selected last from the scene view, for the entity list to scroll to, once.
    to_reveal: Option<u32>,
}

impl Selection {
    /// Changes the selection with the entities numbered `picked`, as `mode` says.
    pub(crate) fn apply(&mut self, mode: SelectMode, picked: impl IntoIterator<Item = u32>) {
        if mode == SelectMode::Replace {
            self.numbers.clear();
        }
        for number in picked {
            let is_selected = mode != SelectMode::Toggle || !self.numbers.remove(&number);
            if is_selected {
                self.numbers.insert(number);
            }
        }
    }

    /// Changes the selection with the entities numbered `picked` in the scene view, as `mode` says; the entity list
    /// scrolls to the first of them that ends up selected.
    pub(crate) fn apply_from_view(&mut self, mode: SelectMode, picked: &[u32]) {
        self.apply(mode, picked.iter().copied());
        self.to_reveal = picked.iter().copied().find(|number| self.contains(*number));
    }

    /// Selects the entity numbered `number` alone, unless it is selected already: a right click on it opens a menu
    /// acting on the selection holding it.
    pub(crate) fn select_for_menu(&mut self, number: u32) {
        if !self.contains(number) {
            self.apply(SelectMode::Replace, [number]);
        }
    }

    /// Selects nothing.
    pub(crate) fn clear(&mut self) {
        self.numbers.clear();
        self.to_reveal = None;
    }

    pub(crate) fn contains(&self, number: u32) -> bool {
        self.numbers.contains(&number)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.numbers.is_empty()
    }

    /// The selected entities' numbers, in order.
    pub(crate) fn numbers(&self) -> impl Iterator<Item = u32> + '_ {
        self.numbers.iter().copied()
    }

    /// The entity the list should scroll to, once.
    pub(crate) fn take_to_reveal(&mut self) -> Option<u32> {
        self.to_reveal.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selected(selection: &Selection) -> Vec<u32> {
        selection.numbers().collect()
    }

    #[test]
    fn keys_choose_how_a_pick_changes_the_selection() {
        assert_eq!(SelectMode::of(Modifiers::NONE), SelectMode::Replace);
        assert_eq!(SelectMode::of(Modifiers::SHIFT), SelectMode::Add);
        assert_eq!(SelectMode::of(Modifiers::COMMAND), SelectMode::Toggle);
        assert_eq!(
            SelectMode::of(Modifiers::COMMAND | Modifiers::SHIFT),
            SelectMode::Toggle
        );
    }

    #[test]
    fn a_pick_replaces_adds_to_or_toggles_the_selection() {
        let mut selection = Selection::default();
        selection.apply(SelectMode::Replace, [3, 5]);
        assert_eq!(selected(&selection), [3, 5]);
        selection.apply(SelectMode::Add, [5, 7]);
        assert_eq!(selected(&selection), [3, 5, 7]);
        selection.apply(SelectMode::Toggle, [3, 9]);
        assert_eq!(selected(&selection), [5, 7, 9]);
        selection.apply(SelectMode::Replace, []);
        assert!(selection.is_empty());
    }

    #[test]
    fn a_menu_acts_on_the_selection_holding_its_entity_or_on_the_entity_alone() {
        let mut selection = Selection::default();
        selection.apply(SelectMode::Replace, [2, 4]);
        selection.select_for_menu(4);
        assert_eq!(selected(&selection), [2, 4]);
        selection.select_for_menu(6);
        assert_eq!(selected(&selection), [6]);
    }

    #[test]
    fn the_list_scrolls_once_to_what_the_view_selected() {
        let mut selection = Selection::default();
        selection.apply(SelectMode::Replace, [4]);
        assert_eq!(selection.take_to_reveal(), None, "the list selected it");
        selection.apply_from_view(SelectMode::Toggle, &[4, 6]);
        assert_eq!(selection.take_to_reveal(), Some(6), "4 left the selection");
        assert_eq!(selection.take_to_reveal(), None);
    }
}
