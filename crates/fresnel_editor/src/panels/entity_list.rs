//! The entity list: the open scene's entities, by number, each with what it is and its tags, filtered by text. A
//! click selects (Ctrl toggles, Shift selects the rows from the one clicked last, Ctrl+Shift adds them), a double
//! click frames the entity in the scene view, a click below the rows selects nothing; the selection is the scene
//! view's. A right click lists the Edit menu's entries that apply there: on an entity, selected first
//! unless the selection holds it, what edits the selection; on the empty part of the list, a new entity or a paste.

use egui::text::LayoutJob;
use egui::{Align, Id, Sense, TextEdit, TextFormat, Ui};
use fresnel_assets::{SceneRegistry, VirtualPath};

use super::entity_menu::{self, EMPTY_LIST_MENU, ENTITY_MENU, EntityEntry, EntityTarget};
use super::{Action, Naming, PanelState};
use crate::entity_summary::EntitySummary;
use crate::scene_view::{FrameRequest, SceneView};
use crate::selection::{SelectMode, Selection};

/// Where egui keeps the filter's text between frames.
const FILTER_ID: &str = "editor.entities.filter";

/// What the entity list changes besides the world: the selection, the scene view it frames entities in, the prefab
/// being named, and the content browser's folder, which prefabs go into.
pub(super) type ListChanges<'a> = (
    &'a mut Selection,
    &'a mut SceneView,
    &'a mut Option<Naming>,
    &'a VirtualPath,
);

/// Shows the entity list in `ui`, and applies what the developer does to `changes` and `actions`.
pub(super) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    (selection, scene_view, naming, folder): ListChanges<'_>,
    actions: &mut Vec<Action>,
) {
    ui.heading("Entities");
    if state.document.scene().is_none() {
        ui.weak("No scene open");
        return;
    }
    let filter_id = Id::unique(FILTER_ID);
    let mut filter: String = ui.data_mut(|data| data.get_temp(filter_id).unwrap_or_default());
    ui.add(TextEdit::singleline(&mut filter).hint_text("Filter"));
    ui.data_mut(|data| data.insert_temp(filter_id, filter.clone()));
    let filter = filter.to_lowercase();
    let registry = state.world.resource::<SceneRegistry>();
    let to_reveal = selection.take_to_reveal();
    let rows: Vec<EntitySummary> = state
        .entities
        .iter()
        .map(|numbered| EntitySummary::of(state.world, registry, numbered))
        .filter(|summary| summary.matches(&filter))
        .collect();
    for summary in &rows {
        let number = summary.number;
        let row = ui.selectable_label(selection.contains(number), row_text(ui, summary));
        if to_reveal == Some(number) {
            row.scroll_to_me(Some(Align::Center));
        }
        if row.double_clicked() {
            selection.apply(SelectMode::Replace, [number]);
            scene_view.request_frame(FrameRequest::Selection);
        } else if row.clicked() {
            let modifiers = ui.input(|input| input.modifiers);
            selection.click(&rows, |row| &row.number, number, modifiers);
        }
        if row.secondary_clicked() {
            selection.select_for_menu(number);
        }
        row.context_menu(|ui| menu(ui, state, ENTITY_MENU, (selection, naming, folder), actions));
    }
    // The rest of the list, down to its bottom.
    let rest = ui.allocate_response(ui.available_size(), Sense::click());
    if rest.clicked() {
        selection.click_nothing(ui.input(|input| input.modifiers));
    }
    rest.context_menu(|ui| {
        menu(
            ui,
            state,
            EMPTY_LIST_MENU,
            (selection, naming, folder),
            actions,
        )
    });
}

/// Shows the right-click menu of `groups` of entries in `ui`.
fn menu(
    ui: &mut Ui,
    state: &PanelState<'_>,
    groups: &[&[EntityEntry]],
    (selection, naming, folder): (&Selection, &mut Option<Naming>, &VirtualPath),
    actions: &mut Vec<Action>,
) {
    let target = EntityTarget {
        selection,
        folder,
        naming,
    };
    entity_menu::show(ui, state, groups, target, actions);
}

/// The text of `summary`'s row: its number, faint, what it is, then its tags, faint.
fn row_text(ui: &Ui, summary: &EntitySummary) -> LayoutJob {
    let style = ui.style();
    let font = egui::TextStyle::Body.resolve(style);
    let strong = TextFormat::simple(font.clone(), style.visuals.text_color());
    let weak = TextFormat::simple(font, style.visuals.weak_text_color());
    let mut job = LayoutJob::default();
    job.append(&format!("{} ", summary.number), 0.0, weak.clone());
    job.append(&summary.name, 0.0, strong);
    if !summary.tags.is_empty() {
        job.append(&format!(" {}", summary.tags.join(", ")), 0.0, weak);
    }
    job
}
