//! The content browser's tiles: an item each, its thumbnail (a sprite's, a prefab's first sprite's) or its kind's
//! glyph, a strip of its kind's color, its name. A tile is selected, opened, dragged, given items when a folder, and
//! lists what can be done with it on a right click.

use std::ops::RangeInclusive;

use egui::load::SizedTexture;
use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, FontId, Id, Image, Rect, Response, ScrollArea, Sense, TextFormat, Ui, vec2};
use fresnel_assets::VirtualPath;

use super::items::{FOLDER_COLOR, Item, ItemKind};
use super::{ContentBrowser, ContentDrag, drop_into, open};
use crate::paint::texture_id;
use crate::panels::name_dialog::NameFor;
use crate::panels::{Action, Naming};
use crate::selection::SelectMode;
use crate::thumbnails::{SPRITE_FILE, Thumbnail, Thumbnails};

/// The sizes a tile's picture may take, in points.
pub(super) const TILE_SIDES: RangeInclusive<f32> = 40.0..=160.0;
/// A tile's picture at first, in points.
const DEFAULT_TILE_SIDE: f32 = 72.0;
/// Where egui keeps the tiles' size, between sessions.
const TILE_SIDE_ID: &str = "editor.content.tile_side";
/// Room around a tile's picture, in points.
const TILE_PADDING: f32 = 4.0;
/// Height of the strip of a kind's color under a picture, in points.
const STRIP_HEIGHT: f32 = 3.0;
/// The glyph's size, as a share of the picture's side.
const GLYPH_SCALE: f32 = 0.6;
/// Lines of a tile's name, at most: longer names end with an ellipsis.
const NAME_ROWS: usize = 2;

/// What the tiles read besides the browser: the scene open (marked), the thumbnails asked for, the entry being
/// named.
pub(super) struct GridContext<'a> {
    pub(super) open_scene: Option<&'a VirtualPath>,
    pub(super) thumbnails: &'a mut Thumbnails,
    pub(super) naming: &'a mut Option<Naming>,
}

/// The tiles' size, as the developer last set it.
pub(super) fn tile_side(ui: &Ui) -> f32 {
    ui.data_mut(|data| *data.get_persisted_mut_or(Id::unique(TILE_SIDE_ID), DEFAULT_TILE_SIDE))
}

/// Sets the tiles' size, kept between sessions.
pub(super) fn set_tile_side(ui: &Ui, side: f32) {
    ui.data_mut(|data| data.insert_persisted(Id::unique(TILE_SIDE_ID), side));
}

/// Shows `items` as tiles in `ui`.
pub(super) fn show(
    ui: &mut Ui,
    items: &[Item],
    browser: &mut ContentBrowser,
    mut context: GridContext<'_>,
    actions: &mut Vec<Action>,
) {
    let side = tile_side(ui);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if items.is_empty() {
            ui.weak(if browser.query().is_searching() {
                "Nothing found"
            } else {
                "Empty folder"
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for item in items {
                let response = tile(ui, item, side, browser, &mut context);
                follow(ui, &response, item, browser, &mut context, actions);
            }
        });
    });
}

/// Draws the tile of `item`, its picture `side` points wide, and returns its response.
fn tile(
    ui: &mut Ui,
    item: &Item,
    side: f32,
    browser: &ContentBrowser,
    context: &mut GridContext<'_>,
) -> Response {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let name_height = ui.fonts_mut(|fonts| fonts.row_height(&font)) * NAME_ROWS as f32;
    let size =
        vec2(side, side + STRIP_HEIGHT + name_height) + vec2(TILE_PADDING, TILE_PADDING) * 2.0;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let visuals = ui.visuals();
    let is_selected = browser.selected.contains(&item.path);
    let background = if is_selected {
        Some(visuals.selection.bg_fill)
    } else if response.hovered() {
        Some(visuals.widgets.hovered.weak_bg_fill)
    } else {
        None
    };
    let painter = ui.painter();
    if let Some(color) = background {
        painter.rect_filled(rect, visuals.widgets.hovered.corner_radius, color);
    }
    let picture = Rect::from_min_size(
        rect.min + vec2(TILE_PADDING, TILE_PADDING),
        vec2(side, side),
    );
    match thumbnail(item, context.thumbnails) {
        Some(thumbnail) => {
            let scale = side / thumbnail.size_px.max_element();
            let fitted = Rect::from_center_size(
                picture.center(),
                vec2(thumbnail.size_px.x, thumbnail.size_px.y) * scale,
            );
            Image::new(SizedTexture::new(
                texture_id(thumbnail.texture),
                fitted.size(),
            ))
            .uv(thumbnail.uv)
            .paint_at(ui, fitted);
        }
        None => {
            let color = if item.kind == ItemKind::Folder {
                FOLDER_COLOR
            } else {
                visuals.text_color()
            };
            painter.text(
                picture.center(),
                Align2::CENTER_CENTER,
                item.kind.glyph(),
                FontId::proportional(side * GLYPH_SCALE),
                color,
            );
        }
    }
    if let Some(color) = item.kind.color() {
        let strip = Rect::from_min_size(picture.left_bottom(), vec2(side, STRIP_HEIGHT));
        painter.rect_filled(strip, 0.0, color);
    }
    let is_open = context.open_scene == Some(&item.path);
    let color = if is_open {
        visuals.strong_text_color()
    } else {
        visuals.text_color()
    };
    let mut job = LayoutJob::simple_format(
        item.path.file_name().to_owned(),
        TextFormat::simple(font, color),
    );
    job.wrap = TextWrapping {
        max_width: side,
        max_rows: NAME_ROWS,
        break_anywhere: true,
        ..TextWrapping::default()
    };
    job.halign = egui::Align::Center;
    let galley = painter.layout_job(job);
    let name_top = picture.center_bottom() + vec2(0.0, STRIP_HEIGHT);
    painter.galley(name_top, galley, color);
    response
}

/// The thumbnail of `item`, once loaded: a sprite's, or a prefab's first sprite's.
fn thumbnail(item: &Item, thumbnails: &mut Thumbnails) -> Option<Thumbnail> {
    match item.kind {
        ItemKind::Sprite => {
            let description = item.path.join(SPRITE_FILE).ok()?;
            thumbnails.sprite(&description).cloned()
        }
        ItemKind::Prefab => thumbnails.prefab(&item.path).cloned(),
        ItemKind::Folder | ItemKind::Scene | ItemKind::Script | ItemKind::Other => None,
    }
}

/// Does what the developer does with the tile of `item`, its `response`.
fn follow(
    ui: &Ui,
    response: &Response,
    item: &Item,
    browser: &mut ContentBrowser,
    context: &mut GridContext<'_>,
    actions: &mut Vec<Action>,
) {
    if item.kind == ItemKind::Folder {
        drop_into(ui, response, &item.path, actions);
    }
    if response.drag_started() && !browser.selected.contains(&item.path) {
        select(browser, item, SelectMode::Replace);
    }
    response.dnd_set_drag_payload(ContentDrag {
        items: browser.selected.iter().cloned().collect(),
        placeable: item.placeable(),
    });
    if response.double_clicked() {
        open(item, browser, actions);
    } else if response.clicked() {
        select(
            browser,
            item,
            SelectMode::of(ui.input(|input| input.modifiers)),
        );
    }
    if response.secondary_clicked() && !browser.selected.contains(&item.path) {
        select(browser, item, SelectMode::Replace);
    }
    let hover = format!("{} ({})", item.path, kind_name(item.kind));
    let response = response.clone().on_hover_text(hover);
    response.context_menu(|ui| menu(ui, item, browser, context, actions));
}

/// Selects `item` in `browser`, as `mode` says.
fn select(browser: &mut ContentBrowser, item: &Item, mode: SelectMode) {
    if mode == SelectMode::Replace {
        browser.selected.clear();
    }
    let is_selected = mode != SelectMode::Toggle || !browser.selected.remove(&item.path);
    if is_selected {
        browser.selected.insert(item.path.clone());
    }
}

/// What an item of `kind` is called, alone.
fn kind_name(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Folder => "folder",
        ItemKind::Prefab => "prefab",
        ItemKind::Sprite => "packed sprite",
        ItemKind::Scene => "scene",
        ItemKind::Script => "script",
        ItemKind::Other => "file",
    }
}

/// The menu of `item`, opened by a right click: open it, show it on disk, rename, duplicate, delete.
fn menu(
    ui: &mut Ui,
    item: &Item,
    browser: &mut ContentBrowser,
    context: &mut GridContext<'_>,
    actions: &mut Vec<Action>,
) {
    let opening = match item.kind {
        ItemKind::Folder | ItemKind::Scene => Some("Open"),
        ItemKind::Sprite => None,
        ItemKind::Prefab | ItemKind::Script | ItemKind::Other => Some("Open in its application"),
    };
    if let Some(label) = opening
        && ui.button(label).clicked()
    {
        open(item, browser, actions);
    }
    if ui.button("Show in the file manager").clicked() {
        actions.push(Action::ShowInSystem(item.path.clone()));
    }
    ui.separator();
    let is_alone = browser.selected.len() <= 1;
    let rename = egui::Button::new("Rename…").shortcut_text("F2");
    if ui.add_enabled(is_alone, rename).clicked() {
        *context.naming = Some(Naming::new(NameFor::Rename(item.path.clone())));
    }
    if ui
        .add_enabled(is_alone, egui::Button::new("Duplicate…"))
        .clicked()
    {
        *context.naming = Some(Naming::new(NameFor::Duplicate(item.path.clone())));
    }
    let delete = egui::Button::new("Delete…").shortcut_text("Delete");
    if ui.add(delete).clicked() {
        let paths = if browser.selected.is_empty() {
            vec![item.path.clone()]
        } else {
            browser.selected.iter().cloned().collect()
        };
        actions.push(Action::AskDelete(paths));
    }
}
