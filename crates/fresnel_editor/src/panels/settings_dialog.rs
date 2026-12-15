//! The panels editing a settings file apart from the scene: the game's project settings (File › Project
//! settings…, ADR 0071) and a sprite's pack settings (the inspector's Pack settings…, ADR 0072). Each setting of
//! the file has a widget, its meaning as a tooltip, and the reason a value is refused, as loading would refuse it.
//! Any change says what it means for the sprites. Save writes the file; Cancel, Escape or a click beside the panel
//! drops the changes.

use egui::{Button, Checkbox, DragValue, Grid, Id, Modal, Response, Slider, SliderClamping, Ui};
use fresnel_assets::{
    CAMERA_ELEVATION_RANGE_DEG, FileSetting, PackSetting, PackSettings, ProjectFile, Setting,
    SettingsFile, ShadowCasting,
};

use super::Action;
use crate::settings_edit::{
    PackEdit, PackedSpriteFiles, ProjectEdit, SettingsEdit, render_again_notice,
};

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
/// What follows a length in meters.
const METERS: &str = " m";
/// The tile a model is given when it is first said to be laid edge to edge: a meter each way.
const DEFAULT_TILE_M: (f32, f32) = (1.0, 1.0);
/// How much a tile's side changes per point dragged, meters.
const TILE_DRAG_SPEED: f64 = 0.01;

/// What a panel shows of a settings file of type `F`: its title, each setting's name and widget, and what a change
/// means.
trait SettingsForm<F: SettingsFile> {
    /// The panel's title.
    fn title(&self) -> String;

    /// What the panel calls `setting`.
    fn label(&self, setting: F::Setting) -> &'static str;

    /// The widget editing `setting` of `file`.
    fn field(&self, ui: &mut Ui, setting: F::Setting, file: &mut F) -> Response;

    /// What the changes made to `edit` mean, shown once it is changed.
    fn notice(&self, edit: &SettingsEdit<F>) -> String;
}

/// Shows the project settings' panel over the whole window while `project` is edited; Save goes to `actions`, and
/// closing it ends the edit.
pub(super) fn show_project(ui: &Ui, project: &mut Option<ProjectEdit>, actions: &mut Vec<Action>) {
    if let Some(edit) = project {
        let is_open = show(
            ui,
            "editor.project_settings",
            &ProjectForm,
            edit,
            (Action::SaveProjectSettings, actions),
        );
        if !is_open {
            *project = None;
        }
    }
}

/// Shows a sprite's pack settings' panel over the whole window while `pack` is edited; Save goes to `actions`, and
/// closing it ends the edit.
pub(super) fn show_pack(ui: &Ui, pack: &mut Option<PackEdit>, actions: &mut Vec<Action>) {
    if let Some(edit) = pack {
        let is_open = show(
            ui,
            "editor.pack_settings",
            &edit.sprite,
            &mut edit.settings,
            (Action::SavePackSettings, actions),
        );
        if !is_open {
            *pack = None;
        }
    }
}

/// Shows the panel of `form` editing `edit`, named `id`; its Save button sends `save` to `actions`. Returns
/// whether it stays open.
fn show<F: SettingsFile>(
    ui: &Ui,
    id: &str,
    form: &impl SettingsForm<F>,
    edit: &mut SettingsEdit<F>,
    (save, actions): (Action, &mut Vec<Action>),
) -> bool {
    let mut is_cancelled = false;
    let modal = Modal::new(Id::unique(id)).show(ui.ctx(), |ui| {
        ui.set_max_width(PANEL_MAX_WIDTH);
        ui.heading(form.title());
        ui.weak(edit.path().display().to_string());
        ui.add_space(ui.spacing().item_spacing.y);
        Grid::new((id, "grid")).num_columns(2).show(ui, |ui| {
            for &setting in F::SETTINGS {
                ui.label(form.label(setting))
                    .on_hover_text(setting.meaning());
                ui.vertical(|ui| {
                    form.field(ui, setting, &mut edit.edited)
                        .on_hover_text(setting.meaning());
                    if let Some(problem) = edit.problem(setting) {
                        ui.colored_label(ui.visuals().error_fg_color, problem.to_string());
                    }
                });
                ui.end_row();
            }
        });
        if edit.is_changed() {
            ui.add_space(ui.spacing().item_spacing.y);
            ui.colored_label(ui.visuals().warn_fg_color, form.notice(edit));
        }
        ui.add_space(ui.spacing().item_spacing.y);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(edit.can_save(), Button::new("Save"))
                .clicked()
            {
                actions.push(save);
            }
            if ui.button("Cancel").clicked() {
                is_cancelled = true;
            }
        });
    });
    !(is_cancelled || modal.should_close())
}

/// The project settings' panel. Angles slide within what suits them, but any value may be typed: the file's
/// checks say whether it is accepted.
struct ProjectForm;

impl SettingsForm<ProjectFile> for ProjectForm {
    fn title(&self) -> String {
        "Project settings".to_owned()
    }

    fn label(&self, setting: Setting) -> &'static str {
        match setting {
            Setting::CameraElevation => "Camera elevation",
            Setting::CameraYaw => "Camera yaw",
            Setting::SpriteDirections => "Sprite directions",
            Setting::PixelsPerMeter => "Pixels per meter",
        }
    }

    fn field(&self, ui: &mut Ui, setting: Setting, file: &mut ProjectFile) -> Response {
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

    fn notice(&self, edit: &ProjectEdit) -> String {
        render_again_notice(edit.path())
    }
}

/// A sprite's pack settings' panel: its directions, the project's unless given; its mipmap levels; the layers kept
/// uncompressed, a box each; what casts its shadows; whether decals land on it, its model's default unless given;
/// whether it is a decal, and one flattening what it lies on; its tile's sides along X and Y, if it is laid edge to
/// edge with others.
impl SettingsForm<PackSettings> for PackedSpriteFiles {
    fn title(&self) -> String {
        format!("Pack settings of {}", self.description)
    }

    fn label(&self, setting: PackSetting) -> &'static str {
        match setting {
            PackSetting::Directions => "Directions",
            PackSetting::Mipmaps => "Mipmap levels",
            PackSetting::Uncompressed => "Uncompressed",
            PackSetting::Shadow => "Shadows cast by",
            PackSetting::Decals => "Takes decals",
            PackSetting::Decal => "Decal",
            PackSetting::Flattens => "Flattens",
            PackSetting::Tile => "Tile",
        }
    }

    fn field(&self, ui: &mut Ui, setting: PackSetting, settings: &mut PackSettings) -> Response {
        match setting {
            PackSetting::Directions => {
                ui.horizontal(|ui| {
                    let mut is_own = settings.directions.is_some();
                    let response = ui.checkbox(&mut is_own, "Own");
                    if response.changed() {
                        settings.directions = is_own.then_some(self.project_directions);
                    }
                    match &mut settings.directions {
                        Some(directions) => {
                            ui.add(DragValue::new(directions).speed(DIRECTIONS_DRAG_SPEED));
                        }
                        None => {
                            ui.weak(format!("the project's, {}", self.project_directions));
                        }
                    }
                    response
                })
                .inner
            }
            PackSetting::Mipmaps => ui.add(Slider::new(
                &mut settings.mipmaps,
                0..=PackSettings::MAX_MIPMAPS,
            )),
            PackSetting::Uncompressed => {
                row(ui, PackSettings::COMPRESSED_COLOR_LAYERS, |ui, layer| {
                    let mut is_uncompressed = settings.is_uncompressed(layer);
                    let changed = ui.add(Checkbox::new(&mut is_uncompressed, layer.name()));
                    if changed.changed() {
                        settings.set_uncompressed(layer, is_uncompressed);
                    }
                    changed
                })
            }
            PackSetting::Shadow => row(ui, ShadowCasting::ALL, |ui, casting| {
                ui.radio_value(&mut settings.shadow, casting, casting.name())
            }),
            PackSetting::Decals => {
                ui.horizontal(|ui| {
                    let mut is_own = settings.decals.is_some();
                    let response = ui.checkbox(&mut is_own, "Own");
                    if response.changed() {
                        settings.decals = is_own.then_some(true);
                    }
                    match &mut settings.decals {
                        Some(decals) => response.union(ui.checkbox(decals, "")),
                        None => {
                            ui.weak("static models only");
                            response
                        }
                    }
                })
                .inner
            }
            PackSetting::Decal => ui.checkbox(&mut settings.decal, "rendered from above"),
            PackSetting::Flattens => {
                ui.add_enabled_ui(settings.decal, |ui| {
                    ui.checkbox(&mut settings.flattens, "levels the surface, as water")
                })
                .inner
            }
            PackSetting::Tile => {
                ui.horizontal(|ui| {
                    let mut is_tile = settings.tile_m.is_some();
                    let mut response = ui.checkbox(&mut is_tile, "Laid edge to edge");
                    if response.changed() {
                        settings.tile_m = is_tile.then_some(DEFAULT_TILE_M);
                    }
                    if let Some((width_m, depth_m)) = &mut settings.tile_m {
                        for side_m in [width_m, depth_m] {
                            let side = DragValue::new(side_m).speed(TILE_DRAG_SPEED).suffix(METERS);
                            response = response.union(ui.add(side));
                        }
                    }
                    response
                })
                .inner
            }
        }
    }

    fn notice(&self, edit: &SettingsEdit<PackSettings>) -> String {
        self.changes_notice(edit)
    }
}

/// A row of one widget per item of `items`, made by `widget`: their responses as one, changed if any changed.
fn row<T: Copy, const N: usize>(
    ui: &mut Ui,
    items: [T; N],
    mut widget: impl FnMut(&mut Ui, T) -> Response,
) -> Response {
    ui.horizontal(|ui| {
        items
            .into_iter()
            .map(|item| widget(ui, item))
            .reduce(|row, each| row.union(each))
            .expect("a row has items")
    })
    .inner
}
