//! The asset browser: the game's content by kind, every layer merged. **Prefabs** and **sprites** as tiles with a
//! thumbnail: a click starts placing one in the scene view. **Scenes**: a double click opens one. **Scripts**: a
//! double click opens one in the system's text editor. **All files**: the content as one tree.

use egui::load::SizedTexture;
use egui::{Button, CollapsingHeader, Id, Image, Ui, vec2};
use fresnel_assets::{EntryKind, VirtualFileSystem, VirtualPath};

use super::{Action, PanelState};
use crate::document::{PREFAB_EXTENSION, SCENE_EXTENSION, files_ending_with, is_scene};
use crate::paint::texture_id;
use crate::thumbnails::{SPRITE_FILE, Thumbnail, Thumbnails};

/// Where egui keeps the tab shown between frames.
const TAB_ID: &str = "editor.assets.tab";
/// How Luau scripts end.
const SCRIPT_EXTENSION: &str = ".luau";
/// The side of a thumbnail, in points.
const THUMBNAIL_SIDE: f32 = 48.0;

/// The kinds of the content the browser shows apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Prefabs,
    Sprites,
    Scenes,
    Scripts,
    AllFiles,
}

impl Tab {
    const ALL: [Self; 5] = [
        Self::Prefabs,
        Self::Sprites,
        Self::Scenes,
        Self::Scripts,
        Self::AllFiles,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Prefabs => "Prefabs",
            Self::Sprites => "Sprites",
            Self::Scenes => "Scenes",
            Self::Scripts => "Scripts",
            Self::AllFiles => "All files",
        }
    }
}

/// Shows the asset browser in `ui`, the content of the world of `state`, the thumbnails of `thumbnails`.
pub(super) fn show(
    ui: &mut Ui,
    state: &PanelState<'_>,
    thumbnails: &mut Thumbnails,
    actions: &mut Vec<Action>,
) {
    let tab_id = Id::unique(TAB_ID);
    let mut tab: Tab = ui.data_mut(|data| data.get_temp(tab_id).unwrap_or_default());
    ui.horizontal(|ui| {
        ui.heading("Assets");
        for shown in Tab::ALL {
            ui.selectable_value(&mut tab, shown, shown.label());
        }
    });
    ui.data_mut(|data| data.insert_temp(tab_id, tab));
    let Some(files) = state.world.resource::<VirtualFileSystem>() else {
        ui.weak("No content");
        return;
    };
    match tab {
        Tab::Prefabs => {
            let prefabs = files_ending_with(files, PREFAB_EXTENSION);
            tiles(ui, &prefabs, actions, |path| {
                let name = path.file_name().trim_end_matches(PREFAB_EXTENSION);
                (name.to_owned(), thumbnails.prefab(path).cloned())
            });
        }
        Tab::Sprites => {
            let sprites = files_ending_with(files, &format!("/{SPRITE_FILE}"));
            tiles(ui, &sprites, actions, |path| {
                (
                    path.parent().file_name().to_owned(),
                    thumbnails.sprite(path).cloned(),
                )
            });
        }
        Tab::Scenes => {
            let open = state.document.scene().map(|(_, path)| path);
            for path in files_ending_with(files, SCENE_EXTENSION) {
                let row = ui.selectable_label(open == Some(&path), path.as_str());
                if row.double_clicked() {
                    actions.push(Action::OpenScene(path));
                }
            }
        }
        Tab::Scripts => {
            for path in files_ending_with(files, SCRIPT_EXTENSION) {
                let row = ui
                    .selectable_label(false, path.as_str())
                    .on_hover_text("Double click: open in the system's text editor");
                if row.double_clicked() {
                    actions.push(Action::OpenInSystem(path));
                }
            }
        }
        Tab::AllFiles => show_directory(ui, files, &VirtualPath::ROOT, actions),
    }
}

/// Shows `paths` as tiles, each named and drawn as `tile` says: a click starts placing it.
fn tiles(
    ui: &mut Ui,
    paths: &[VirtualPath],
    actions: &mut Vec<Action>,
    mut tile: impl FnMut(&VirtualPath) -> (String, Option<Thumbnail>),
) {
    if paths.is_empty() {
        ui.weak("None in the content");
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for path in paths {
            let (name, thumbnail) = tile(path);
            let button = match thumbnail {
                Some(thumbnail) => Button::image_and_text(image(&thumbnail), name),
                None => Button::new(name).min_size(vec2(0.0, THUMBNAIL_SIDE)),
            };
            let response = ui.add(button).on_hover_text(format!(
                "{path}: click, then click in the scene to place it"
            ));
            if response.clicked() {
                actions.push(Action::StartPlacing(path.clone()));
            }
        }
    });
}

/// The image of `thumbnail`, fitted in a square thumbnail.
fn image(thumbnail: &Thumbnail) -> Image<'static> {
    let scale = THUMBNAIL_SIDE / thumbnail.size_px.max_element();
    let size = vec2(thumbnail.size_px.x, thumbnail.size_px.y) * scale;
    Image::new(SizedTexture::new(texture_id(thumbnail.texture), size)).uv(thumbnail.uv)
}

/// Shows the entries of `directory`, each subdirectory as a section opened on demand: only what is open is listed.
/// A double click opens a scene in the editor, a script in the system's text editor.
fn show_directory(
    ui: &mut Ui,
    files: &VirtualFileSystem,
    directory: &VirtualPath,
    actions: &mut Vec<Action>,
) {
    let Ok(entries) = files.list(directory) else {
        return;
    };
    for entry in entries {
        let name = entry.path.file_name();
        match entry.kind {
            EntryKind::Directory => {
                CollapsingHeader::new(name)
                    .id_salt(entry.path.as_str())
                    .show(ui, |ui| show_directory(ui, files, entry.path, actions));
            }
            EntryKind::File => {
                let response = ui.selectable_label(false, name);
                if response.double_clicked() {
                    if is_scene(entry.path) {
                        actions.push(Action::OpenScene(entry.path.clone()));
                    } else if entry.path.as_str().ends_with(SCRIPT_EXTENSION) {
                        actions.push(Action::OpenInSystem(entry.path.clone()));
                    }
                }
                response.on_hover_text(entry.path.as_str());
            }
        }
    }
}
