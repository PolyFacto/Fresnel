//! The question naming a new file of the content: a scene (File › New scene), a prefab of the selected entities
//! (Edit › Make prefab). The name must make a path of the content no file holds yet.

use egui::{Id, Key, Modal, TextEdit, Ui};
use fresnel_assets::VirtualFileSystem;
use fresnel_ecs::World;

use super::Action;
use crate::new_files::NewFile;

/// A new file being named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Naming {
    kind: NewFile,
    name: String,
}

impl Naming {
    /// A file of `kind`, its name not typed yet.
    pub(crate) fn new(kind: NewFile) -> Self {
        Self {
            kind,
            name: String::new(),
        }
    }
}

/// Asks over the whole window for the name of the file `naming` waits for, if any, in the content of `world`; the
/// answer, once given, goes to `actions`, and the question goes. Escape, or a click beside it, cancels.
pub(super) fn show(ui: &Ui, world: &World, naming: &mut Option<Naming>, actions: &mut Vec<Action>) {
    let Some(asked) = naming else {
        return;
    };
    let label = asked.kind.label();
    let path = asked.kind.path(&asked.name).and_then(|path| {
        let files = world.resource::<VirtualFileSystem>();
        if files.is_some_and(|files| files.exists(&path)) {
            Err(format!("`{path}` exists already"))
        } else {
            Ok(path)
        }
    });
    let mut is_done = false;
    let modal = Modal::new(Id::unique("editor.name_dialog")).show(ui.ctx(), |ui| {
        ui.heading(format!("New {label}"));
        let field = ui.add(TextEdit::singleline(&mut asked.name).hint_text("Name"));
        field.request_focus();
        match &path {
            Ok(path) => ui.weak(path.as_str()),
            Err(problem) => ui.colored_label(ui.visuals().error_fg_color, problem),
        };
        // The field keeps the keys while the question is asked: Enter answers it.
        let is_entered = ui.input(|input| input.key_pressed(Key::Enter));
        ui.horizontal(|ui| {
            let create = ui.add_enabled(path.is_ok(), egui::Button::new("Create"));
            if (create.clicked() || is_entered) && path.is_ok() {
                actions.push(Action::NewFile(asked.kind, asked.name.clone()));
                is_done = true;
            }
            if ui.button("Cancel").clicked() {
                is_done = true;
            }
        });
    });
    if is_done || modal.should_close() {
        *naming = None;
    }
}
