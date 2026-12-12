//! The entity list: the open scene's entities, by their number in its file.

use egui::{ScrollArea, Ui};
use fresnel_assets::SceneSpawner;

use super::PanelState;

/// Shows the entity list in `ui`.
pub(super) fn show(ui: &mut Ui, state: &PanelState<'_>) {
    ui.heading("Entities");
    let entities = state.document.scene().and_then(|(scene, _)| {
        let spawner = state.world.resource::<SceneSpawner>()?;
        Some(spawner.numbered(scene))
    });
    let Some(entities) = entities else {
        ui.weak("No scene open");
        return;
    };
    ScrollArea::vertical().show(ui, |ui| {
        for (id, _) in entities {
            ui.label(format!("Entity {id}"));
        }
    });
}
