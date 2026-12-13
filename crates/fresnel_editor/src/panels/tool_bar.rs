//! The tool bar, under the menus while editing: the grid (shown, snapping, its cell, its steps of height, the
//! height of the plane things are placed on), and what is being placed, with the keys placing it.

use egui::{DragValue, Ui};

use crate::scene_view::SceneView;

/// The smallest cell and step of heights, in meters: a centimeter.
const MIN_STEP_M: f32 = 0.01;
/// How fast dragging a step changes it, in meters per point.
const STEP_DRAG_SPEED: f32 = 0.01;

/// Shows the tool bar of `scene_view` in `ui`.
pub(super) fn show(ui: &mut Ui, scene_view: &mut SceneView) {
    ui.horizontal(|ui| {
        let grid = scene_view.grid_mut();
        ui.checkbox(&mut grid.is_shown, "Grid");
        ui.checkbox(&mut grid.snaps, "Snap (G)");
        ui.label("Cell");
        let settings = &mut grid.settings;
        ui.add(
            DragValue::new(&mut settings.step_m)
                .range(MIN_STEP_M..=f32::MAX)
                .speed(STEP_DRAG_SPEED)
                .suffix(" m"),
        );
        ui.label("Height step");
        ui.add(
            DragValue::new(&mut settings.height_step_m)
                .range(MIN_STEP_M..=f32::MAX)
                .speed(STEP_DRAG_SPEED)
                .suffix(" m"),
        );
        ui.label("Plane height");
        let speed = settings.height_step_m;
        ui.add(DragValue::new(&mut grid.plane_m).speed(speed).suffix(" m"));
        if let Some(placement) = scene_view.placement() {
            ui.separator();
            let how = if placement.is_dragged {
                "dropped in the view, it is placed there; R turns it, Escape cancels"
            } else {
                "a click places it, R turns it, Escape or a right click stops"
            };
            ui.label(format!("Placing {}: {how}", placement.name));
        }
    });
}
