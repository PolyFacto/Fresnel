//! The entries editing the open scene's entities, shared by the Edit menu and the entity list's right-click menus:
//! wherever one is offered, it runs the same command and shows the same shortcut. Those that cannot apply are greyed
//! out, and all of them while the game plays. New light and New volume open menus of the lights and the volumes
//! they make.

use egui::{Button, Ui};
use fresnel_assets::VirtualPath;

use super::{Action, NameFor, Naming, PanelState};
use crate::new_files::NewFile;
use crate::new_lights::NewLight;
use crate::new_volumes::NewVolume;
use crate::selection::Selection;

/// An entry editing the open scene's entities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntityEntry {
    /// Makes a new entity at the center of the scene view.
    NewEntity,
    /// Opens the menu of the lights it makes over the center of the scene view, lit.
    NewLight,
    /// Opens the menu of the volumes it makes standing at the center of the scene view.
    NewVolume,
    /// Copies the selection to the system's clipboard.
    Copy,
    /// Places the entities the system's clipboard holds.
    Paste,
    /// Places a copy of the selection.
    Duplicate,
    /// Deletes the selection.
    Delete,
    /// Names a prefab of the selection, written into the content browser's folder.
    MakePrefab,
}

/// The Edit menu's entries, after Undo and Redo.
pub(super) const EDIT_MENU: &[&[EntityEntry]] = &[
    &[
        EntityEntry::NewEntity,
        EntityEntry::NewLight,
        EntityEntry::NewVolume,
    ],
    &[
        EntityEntry::Copy,
        EntityEntry::Duplicate,
        EntityEntry::Delete,
    ],
    &[EntityEntry::MakePrefab],
];
/// The menu of a right click on an entity of the list.
pub(super) const ENTITY_MENU: &[&[EntityEntry]] = &[
    &[
        EntityEntry::NewEntity,
        EntityEntry::NewLight,
        EntityEntry::NewVolume,
    ],
    &[
        EntityEntry::Copy,
        EntityEntry::Paste,
        EntityEntry::Duplicate,
        EntityEntry::Delete,
    ],
    &[EntityEntry::MakePrefab],
];
/// The menu of a right click on the empty part of the list.
pub(super) const EMPTY_LIST_MENU: &[&[EntityEntry]] = &[&[
    EntityEntry::NewEntity,
    EntityEntry::NewLight,
    EntityEntry::NewVolume,
    EntityEntry::Paste,
]];

/// What the entries act on besides the panels' state: the selection, the folder prefabs go into (the content
/// browser's), the new file being named.
pub(super) struct EntityTarget<'a> {
    pub(super) selection: &'a Selection,
    pub(super) folder: &'a VirtualPath,
    pub(super) naming: &'a mut Option<Naming>,
}

impl EntityEntry {
    /// Its label in a menu.
    fn label(self) -> &'static str {
        match self {
            Self::NewEntity => "New entity",
            Self::NewLight => "New light",
            Self::NewVolume => "New volume",
            Self::Copy => "Copy",
            Self::Paste => "Paste",
            Self::Duplicate => "Duplicate",
            Self::Delete => "Delete",
            Self::MakePrefab => "Make prefab…",
        }
    }

    /// The shortcut doing the same, shown beside it.
    fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::NewEntity => Some("Ctrl+Shift+N"),
            Self::Copy => Some("Ctrl+C"),
            Self::Paste => Some("Ctrl+V"),
            Self::Duplicate => Some("Ctrl+D"),
            Self::Delete => Some("Delete"),
            Self::NewLight | Self::NewVolume | Self::MakePrefab => None,
        }
    }

    /// Whether it applies in `state` to `selection`: never while the game plays; a new entity, a new light, a new
    /// volume and a paste need an open scene, a paste entities in the clipboard; the others need a selection.
    fn is_enabled(self, state: &PanelState<'_>, selection: &Selection) -> bool {
        if state.is_playing() {
            return false;
        }
        let has_scene = state.document.scene().is_some();
        match self {
            Self::NewEntity | Self::NewLight | Self::NewVolume => has_scene,
            Self::Paste => has_scene && state.pasteable.is_some(),
            Self::Copy | Self::Duplicate | Self::Delete | Self::MakePrefab => !selection.is_empty(),
        }
    }

    /// Runs it: an action for the frame, or the prefab's name asked for. New light and New volume run from their
    /// own menus.
    fn run(self, state: &PanelState<'_>, target: &mut EntityTarget<'_>, actions: &mut Vec<Action>) {
        let action = match self {
            Self::NewEntity => Action::NewEntity,
            Self::NewLight | Self::NewVolume => return,
            Self::Copy => Action::Copy,
            Self::Paste => match state.pasteable {
                Some(text) => Action::Paste(text.to_owned()),
                None => return,
            },
            Self::Duplicate => Action::Duplicate,
            Self::Delete => Action::Delete,
            Self::MakePrefab => {
                *target.naming = Some(Naming::new(NameFor::NewFile(
                    NewFile::PrefabOfSelection,
                    target.folder.clone(),
                )));
                return;
            }
        };
        actions.push(action);
    }
}

/// Shows `groups` of entries in `ui`, a separator between two groups, running the one clicked.
pub(super) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    groups: &[&[EntityEntry]],
    mut target: EntityTarget<'_>,
    actions: &mut Vec<Action>,
) {
    for (index, group) in groups.iter().enumerate() {
        if index > 0 {
            ui.separator();
        }
        for &entry in *group {
            let is_enabled = entry.is_enabled(state, target.selection);
            let kinds: Option<Vec<(&str, Action)>> = match entry {
                EntityEntry::NewLight => Some(
                    NewLight::ALL
                        .map(|light| (light.label(), Action::NewLight(light)))
                        .to_vec(),
                ),
                EntityEntry::NewVolume => Some(
                    NewVolume::ALL
                        .map(|volume| (volume.label(), Action::NewVolume(volume)))
                        .to_vec(),
                ),
                _ => None,
            };
            if let Some(kinds) = kinds {
                ui.add_enabled_ui(is_enabled, |ui| kinds_menu(ui, entry, kinds, actions));
                continue;
            }
            let mut button = Button::new(entry.label());
            if let Some(shortcut) = entry.shortcut() {
                button = button.shortcut_text(shortcut);
            }
            if ui.add_enabled(is_enabled, button).clicked() {
                entry.run(state, &mut target, actions);
            }
        }
    }
}

/// Shows the menu of `entry` in `ui`, the `kinds` it makes by their labels, making the one clicked.
fn kinds_menu(
    ui: &mut Ui,
    entry: EntityEntry,
    kinds: Vec<(&str, Action)>,
    actions: &mut Vec<Action>,
) {
    ui.menu_button(entry.label(), |ui| {
        for (label, action) in kinds {
            if ui.button(label).clicked() {
                actions.push(action);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use fresnel_render::DebugView;

    use super::*;
    use crate::document::Document;
    use crate::hints::InspectorHints;
    use crate::history::History;
    use crate::panels::{FrameRate, PlayState};
    use crate::scene_entities::SceneEntities;
    use crate::selection::SelectMode;
    use crate::test_support::scene_world;

    /// The entries enabled with `document` open, as `play` stands, `pasteable` in the clipboard, `selection`
    /// selected.
    fn enabled(
        document: &Document,
        play: PlayState,
        pasteable: Option<&str>,
        selection: &Selection,
    ) -> Vec<EntityEntry> {
        let (world, _) = scene_world("(entities: {})", |_| {});
        let (entities, frame_rate) = (SceneEntities::default(), FrameRate::default());
        let (history, hints) = (History::default(), InspectorHints::default());
        let state = PanelState {
            world: &world,
            document,
            entities: &entities,
            debug_view: DebugView::Picture,
            crowded_shadows: 0.0,
            frame_rate: &frame_rate,
            history: &history,
            hints: &hints,
            waiting: None,
            play,
            has_project_file: false,
            pasteable,
        };
        ENTITY_MENU
            .iter()
            .flat_map(|group| group.iter().copied())
            .filter(|entry| entry.is_enabled(&state, selection))
            .collect()
    }

    #[test]
    fn entries_that_cannot_apply_are_greyed_out() {
        let mut document = Document::default();
        let (none, mut selected) = (Selection::default(), Selection::default());
        selected.apply(SelectMode::Replace, [1]);
        let entities = Some("(entities: { 1: (Height: 2) })");
        assert!(enabled(&document, PlayState::Stopped, entities, &none).is_empty());

        let (mut world, _) = scene_world("(entities: {})", |_| {});
        let path = VirtualPath::new("scenes/hole.scene.ron").expect("a valid test path");
        document.open(&mut world, path);
        assert_eq!(
            enabled(&document, PlayState::Stopped, None, &none),
            [
                EntityEntry::NewEntity,
                EntityEntry::NewLight,
                EntityEntry::NewVolume
            ]
        );
        assert_eq!(
            enabled(&document, PlayState::Stopped, entities, &selected),
            [
                EntityEntry::NewEntity,
                EntityEntry::NewLight,
                EntityEntry::NewVolume,
                EntityEntry::Copy,
                EntityEntry::Paste,
                EntityEntry::Duplicate,
                EntityEntry::Delete,
                EntityEntry::MakePrefab,
            ]
        );
        assert!(enabled(&document, PlayState::Playing, entities, &selected).is_empty());
    }
}
