//! What the developer selected: entities of the open scene, by their number in its file, so that a selection
//! survives the scene's reloads and saves; the scene view and the entity list share it. Lists (the entity list, the
//! content browser's tiles) select through the same set, which also keeps where a range starts.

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
    /// The mode of the keys `modifiers` holds in the scene view: Ctrl first, then Shift. Lists read Shift otherwise
    /// ([`SelectedSet::click`]).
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

/// A selection of items, in their order, and the anchor a range selected in a list starts from.
#[derive(Debug)]
pub(crate) struct SelectedSet<T> {
    items: BTreeSet<T>,
    /// The item clicked last without Shift in a list.
    anchor: Option<T>,
}

impl<T> Default for SelectedSet<T> {
    fn default() -> Self {
        Self {
            items: BTreeSet::new(),
            anchor: None,
        }
    }
}

impl<T: Ord + Clone> SelectedSet<T> {
    /// Changes the selection with `picked`, as `mode` says. The anchor stays.
    pub(crate) fn apply(&mut self, mode: SelectMode, picked: impl IntoIterator<Item = T>) {
        if mode == SelectMode::Replace {
            self.items.clear();
        }
        for item in picked {
            let is_selected = mode != SelectMode::Toggle || !self.items.remove(&item);
            if is_selected {
                self.items.insert(item);
            }
        }
    }

    /// Changes the selection after a click on `clicked`, in a list showing `rows` in that order, each row's item
    /// read by `item_of`, with the keys `modifiers` held. A click selects `clicked` alone, Ctrl toggles it; both
    /// make it the anchor. Shift selects the rows from the anchor to `clicked`, either way; Ctrl+Shift adds them.
    /// Shift acts as a click while no anchor shows in `rows`.
    pub(crate) fn click<R>(
        &mut self,
        rows: &[R],
        item_of: impl Fn(&R) -> &T,
        clicked: &T,
        modifiers: Modifiers,
    ) {
        let range = match &self.anchor {
            Some(anchor) if modifiers.shift => between(rows, &item_of, anchor, clicked),
            _ => None,
        };
        match range {
            Some(range) => {
                let mode = if modifiers.command {
                    SelectMode::Add
                } else {
                    SelectMode::Replace
                };
                self.apply(mode, range.iter().map(|row| item_of(row).clone()));
            }
            None => {
                let mode = if modifiers.command {
                    SelectMode::Toggle
                } else {
                    SelectMode::Replace
                };
                self.apply(mode, [clicked.clone()]);
                self.anchor = Some(clicked.clone());
            }
        }
    }

    /// Changes the selection after a click on none of a list's rows, with the keys `modifiers` held: nothing is
    /// selected then, unless Ctrl or Shift is held, as in a file manager.
    pub(crate) fn click_nothing(&mut self, modifiers: Modifiers) {
        if !modifiers.command && !modifiers.shift {
            self.clear();
        }
    }

    /// Selects `item` alone, unless it is selected already: a right click on it opens a menu acting on the
    /// selection holding it.
    pub(crate) fn select_for_menu(&mut self, item: &T) {
        if !self.contains(item) {
            self.apply(SelectMode::Replace, [item.clone()]);
            self.anchor = Some(item.clone());
        }
    }

    /// Makes `anchor` where a range selected in a list starts.
    pub(crate) fn set_anchor(&mut self, anchor: Option<T>) {
        self.anchor = anchor;
    }

    /// Selects nothing, and forgets the anchor.
    pub(crate) fn clear(&mut self) {
        self.items.clear();
        self.anchor = None;
    }

    /// Keeps the items, the anchor included, that `keep` accepts.
    pub(crate) fn retain(&mut self, keep: impl Fn(&T) -> bool) {
        self.items.retain(|item| keep(item));
        self.anchor = self.anchor.take().filter(|anchor| keep(anchor));
    }

    /// Replaces each item, the anchor included, by what `follow` makes of it.
    pub(crate) fn follow(&mut self, follow: impl Fn(&T) -> T) {
        self.items = self.items.iter().map(&follow).collect();
        self.anchor = self.anchor.as_ref().map(follow);
    }

    pub(crate) fn contains(&self, item: &T) -> bool {
        self.items.contains(item)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The selected items, in order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }
}

/// The rows of `rows` from the one holding `from` to the one holding `to`, both included, whichever comes first;
/// `None` unless both show.
fn between<'a, R, T: PartialEq>(
    rows: &'a [R],
    item_of: impl Fn(&R) -> &T,
    from: &T,
    to: &T,
) -> Option<&'a [R]> {
    let start = rows.iter().position(|row| item_of(row) == from)?;
    let end = rows.iter().position(|row| item_of(row) == to)?;
    Some(&rows[start.min(end)..=start.max(end)])
}

/// The selected entities of the open scene, by number.
#[derive(Debug, Default)]
pub(crate) struct Selection {
    numbers: SelectedSet<u32>,
    /// The entity selected last from the scene view, for the entity list to scroll to, once.
    to_reveal: Option<u32>,
}

impl Selection {
    /// Changes the selection with the entities numbered `picked`, as `mode` says.
    pub(crate) fn apply(&mut self, mode: SelectMode, picked: impl IntoIterator<Item = u32>) {
        self.numbers.apply(mode, picked);
    }

    /// Changes the selection with the entities numbered `picked` in the scene view, as `mode` says; the entity list
    /// scrolls to the first of them that ends up selected, and a range selected in it starts there.
    pub(crate) fn apply_from_view(&mut self, mode: SelectMode, picked: &[u32]) {
        self.apply(mode, picked.iter().copied());
        self.to_reveal = picked.iter().copied().find(|number| self.contains(*number));
        self.numbers.set_anchor(self.to_reveal);
    }

    /// Changes the selection after a click on the entity numbered `clicked` in a list showing `rows` in that order,
    /// as [`SelectedSet::click`] does.
    pub(crate) fn click<R>(
        &mut self,
        rows: &[R],
        number_of: impl Fn(&R) -> &u32,
        clicked: u32,
        modifiers: Modifiers,
    ) {
        self.numbers.click(rows, number_of, &clicked, modifiers);
    }

    /// Changes the selection after a click on none of a list's rows, as [`SelectedSet::click_nothing`] does.
    pub(crate) fn click_nothing(&mut self, modifiers: Modifiers) {
        self.numbers.click_nothing(modifiers);
    }

    /// Selects the entity numbered `number` alone, unless it is selected already: a right click on it opens a menu
    /// acting on the selection holding it.
    pub(crate) fn select_for_menu(&mut self, number: u32) {
        self.numbers.select_for_menu(&number);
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

    fn items(set: &SelectedSet<char>) -> String {
        set.iter().collect()
    }

    /// Clicks `clicked` in a list showing `rows`, with `modifiers` held.
    fn click(set: &mut SelectedSet<char>, rows: &str, clicked: char, modifiers: Modifiers) {
        let rows: Vec<char> = rows.chars().collect();
        set.click(&rows, |row| row, &clicked, modifiers);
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
    fn shift_selects_the_rows_from_the_anchor_either_way() {
        let rows = "abcdef";
        let mut set = SelectedSet::default();
        click(&mut set, rows, 'b', Modifiers::NONE);
        click(&mut set, rows, 'e', Modifiers::SHIFT);
        assert_eq!(items(&set), "bcde");
        click(&mut set, rows, 'a', Modifiers::SHIFT);
        assert_eq!(items(&set), "ab", "the anchor stays at b");
        click(&mut set, "fedcba", 'd', Modifiers::SHIFT);
        assert_eq!(items(&set), "bcd", "in the order shown");
    }

    #[test]
    fn ctrl_moves_the_anchor_and_ctrl_shift_adds_a_range() {
        let rows = "abcdef";
        let mut set = SelectedSet::default();
        click(&mut set, rows, 'a', Modifiers::NONE);
        click(&mut set, rows, 'd', Modifiers::COMMAND);
        assert_eq!(items(&set), "ad");
        click(&mut set, rows, 'f', Modifiers::COMMAND | Modifiers::SHIFT);
        assert_eq!(items(&set), "adef");
        click(&mut set, rows, 'e', Modifiers::COMMAND);
        assert_eq!(items(&set), "adf", "Ctrl toggles");
    }

    #[test]
    fn shift_without_an_anchor_shown_acts_as_a_click() {
        let mut set = SelectedSet::default();
        click(&mut set, "abc", 'b', Modifiers::SHIFT);
        assert_eq!(items(&set), "b");
        click(&mut set, "xyz", 'y', Modifiers::SHIFT);
        assert_eq!(items(&set), "y", "the anchor is filtered out");
        click(&mut set, "xyz", 'z', Modifiers::SHIFT);
        assert_eq!(items(&set), "yz");
    }

    #[test]
    fn the_anchor_follows_the_items() {
        let mut set = SelectedSet::default();
        click(&mut set, "abc", 'a', Modifiers::NONE);
        set.follow(|item| item.to_ascii_uppercase());
        click(&mut set, "ABC", 'C', Modifiers::SHIFT);
        assert_eq!(items(&set), "ABC");
        set.retain(|item| *item != 'A');
        click(&mut set, "ABC", 'B', Modifiers::SHIFT);
        assert_eq!(items(&set), "B", "the anchor went with A");
    }

    #[test]
    fn a_click_on_no_row_selects_nothing_unless_ctrl_or_shift_is_held() {
        let mut set = SelectedSet::default();
        click(&mut set, "abc", 'b', Modifiers::NONE);
        set.click_nothing(Modifiers::SHIFT);
        set.click_nothing(Modifiers::COMMAND);
        assert_eq!(items(&set), "b");
        set.click_nothing(Modifiers::NONE);
        assert!(set.is_empty());
        click(&mut set, "abc", 'c', Modifiers::SHIFT);
        assert_eq!(items(&set), "c", "the anchor went too");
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

    #[test]
    fn a_range_in_the_list_starts_from_what_the_view_selected() {
        let mut selection = Selection::default();
        selection.apply_from_view(SelectMode::Replace, &[3]);
        selection.click(&[1, 2, 3, 4, 5], |row| row, 5, Modifiers::SHIFT);
        assert_eq!(selected(&selection), [3, 4, 5]);
    }
}
