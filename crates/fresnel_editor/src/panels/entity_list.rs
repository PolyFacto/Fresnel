//! The entity list: the open scene's entities, by number, each with what it is and its tags, filtered by text. A
//! click selects (Ctrl toggles, Shift adds), a double click frames the entity in the scene view; the selection is
//! the scene view's.

use egui::text::LayoutJob;
use egui::{Align, Id, TextEdit, TextFormat, Ui};
use fresnel_assets::SceneRegistry;

use super::PanelState;
use crate::entity_summary::EntitySummary;
use crate::scene_view::{FrameRequest, SceneView};
use crate::selection::{SelectMode, Selection};

/// Where egui keeps the filter's text between frames.
const FILTER_ID: &str = "editor.entities.filter";

/// Shows the entity list in `ui`; changes `selection` and frames entities in `scene_view` as the developer asks.
pub(super) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    selection: &mut Selection,
    scene_view: &mut SceneView,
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
    for numbered in state.entities.iter() {
        let summary = EntitySummary::of(state.world, registry, numbered);
        if !summary.matches(&filter) {
            continue;
        }
        let number = summary.number;
        let row = ui.selectable_label(selection.contains(number), row_text(ui, &summary));
        if to_reveal == Some(number) {
            row.scroll_to_me(Some(Align::Center));
        }
        if row.double_clicked() {
            selection.apply(SelectMode::Replace, [number]);
            scene_view.request_frame(FrameRequest::Selection);
        } else if row.clicked() {
            selection.apply(SelectMode::of(ui.input(|input| input.modifiers)), [number]);
        }
    }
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
