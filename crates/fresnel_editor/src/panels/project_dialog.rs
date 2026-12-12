//! The game's project settings (File › Project settings…, ADR 0071): each setting of its `project.ron` with a
//! widget, angles in degrees, its meaning as a tooltip, and the reason a value is refused, as loading would refuse
//! it. Any change warns that every sprite must be rendered again. Save writes the file; Cancel, Escape or a click
//! beside the panel drops the changes.

use egui::{Button, DragValue, Grid, Id, Modal, Response, Slider, SliderClamping, Ui};
use fresnel_assets::{CAMERA_ELEVATION_RANGE_DEG, ProjectFile, Setting};

use super::Action;
use crate::project_settings::{ProjectEdit, render_again_notice};

/// Widest the panel grows, in points: the warning wraps within it.
const PANEL_MAX_WIDTH: f32 = 440.0;
/// The yaws the slider spans, in degrees: a full turn. Typed values may go beyond, as the file accepts any.
const YAW_SLIDER_RANGE_DEG: std::ops::RangeInclusive<f32> = 0.0..=360.0;
/// What follows an angle.
const DEGREES: &str = "°";
/// What follows the sprites' pixels per meter.
const PIXELS_PER_METER: &str = " px/m";
/// How much the sprites' directions change per point dragged: slowly, a count.
const DIRECTIONS_DRAG_SPEED: f64 = 0.05;
/// How much the sprites' pixels per meter change per point dragged.
const PIXELS_PER_METER_DRAG_SPEED: f64 = 0.5;

/// Shows the panel over the whole window while `project` is edited; Save goes to `actions`, and closing it ends
/// the edit.
pub(super) fn show(ui: &Ui, project: &mut Option<ProjectEdit>, actions: &mut Vec<Action>) {
    let Some(edit) = project else {
        return;
    };
    let mut is_cancelled = false;
    let modal = Modal::new(Id::unique("editor.project_settings")).show(ui.ctx(), |ui| {
        ui.set_max_width(PANEL_MAX_WIDTH);
        ui.heading("Project settings");
        ui.weak(edit.path().display().to_string());
        ui.add_space(ui.spacing().item_spacing.y);
        Grid::new("editor.project_settings.grid")
            .num_columns(2)
            .show(ui, |ui| {
                for setting in Setting::ALL {
                    ui.label(label(setting)).on_hover_text(setting.meaning());
                    ui.vertical(|ui| {
                        field(ui, setting, &mut edit.edited).on_hover_text(setting.meaning());
                        if let Some(problem) = edit.problem(setting) {
                            ui.colored_label(ui.visuals().error_fg_color, problem.to_string());
                        }
                    });
                    ui.end_row();
                }
            });
        if edit.is_changed() {
            ui.add_space(ui.spacing().item_spacing.y);
            ui.colored_label(ui.visuals().warn_fg_color, render_again_notice(edit.path()));
        }
        ui.add_space(ui.spacing().item_spacing.y);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(edit.can_save(), Button::new("Save"))
                .clicked()
            {
                actions.push(Action::SaveProjectSettings);
            }
            if ui.button("Cancel").clicked() {
                is_cancelled = true;
            }
        });
    });
    if is_cancelled || modal.should_close() {
        *project = None;
    }
}

/// What the panel calls `setting`.
fn label(setting: Setting) -> &'static str {
    match setting {
        Setting::CameraElevation => "Camera elevation",
        Setting::CameraYaw => "Camera yaw",
        Setting::SpriteDirections => "Sprite directions",
        Setting::PixelsPerMeter => "Pixels per meter",
    }
}

/// The widget editing `setting` of `file`. Angles slide within what suits them, but any value may be typed: the
/// file's checks say whether it is accepted.
fn field(ui: &mut Ui, setting: Setting, file: &mut ProjectFile) -> Response {
    match setting {
        Setting::CameraElevation => ui.add(
            Slider::new(&mut file.camera_elevation_deg, CAMERA_ELEVATION_RANGE_DEG)
                .clamping(SliderClamping::Never)
                .suffix(DEGREES),
        ),
        Setting::CameraYaw => ui.add(
            Slider::new(&mut file.camera_yaw_deg, YAW_SLIDER_RANGE_DEG)
                .clamping(SliderClamping::Never)
                .suffix(DEGREES),
        ),
        Setting::SpriteDirections => {
            ui.add(DragValue::new(&mut file.sprite_directions).speed(DIRECTIONS_DRAG_SPEED))
        }
        Setting::PixelsPerMeter => ui.add(
            DragValue::new(&mut file.pixels_per_meter)
                .speed(PIXELS_PER_METER_DRAG_SPEED)
                .suffix(PIXELS_PER_METER),
        ),
    }
}
