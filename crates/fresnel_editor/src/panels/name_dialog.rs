//! The question naming an entry of the content: a new scene (File › New scene), a new prefab of the selected
//! entities (Edit › Make prefab), a new folder, an entry renamed or duplicated (the content browser). The name must
//! make a path of the content no entry holds yet.

use egui::{Id, Key, Modal, TextEdit, Ui};
use fresnel_assets::{VirtualFileSystem, VirtualPath};
use fresnel_ecs::World;

use super::Action;
use super::content_browser::copy_name;
use crate::content_ops::ContentOp;
use crate::new_files::NewFile;

/// What a name is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NameFor {
    /// A new file of this kind, in this folder.
    NewFile(NewFile, VirtualPath),
    /// A new folder, in this folder.
    NewFolder(VirtualPath),
    /// This entry, renamed in its folder.
    Rename(VirtualPath),
    /// A copy of this entry, beside it.
    Duplicate(VirtualPath),
}

/// An entry being named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Naming {
    purpose: NameFor,
    name: String,
}

impl Naming {
    /// Asks for the name `purpose` needs: empty at first for a new entry, the entry's own for a rename, a copy's
    /// for a duplicate.
    pub(crate) fn new(purpose: NameFor) -> Self {
        let name = match &purpose {
            NameFor::NewFile(..) | NameFor::NewFolder(_) => String::new(),
            NameFor::Rename(path) => path.file_name().to_owned(),
            NameFor::Duplicate(path) => copy_name(path.file_name()),
        };
        Self { purpose, name }
    }

    /// The question's title.
    fn title(&self) -> String {
        match &self.purpose {
            NameFor::NewFile(kind, _) => format!("New {}", kind.label()),
            NameFor::NewFolder(_) => "New folder".to_owned(),
            NameFor::Rename(path) => format!("Rename `{}`", path.file_name()),
            NameFor::Duplicate(path) => format!("Duplicate `{}`", path.file_name()),
        }
    }

    /// The button answering it.
    fn verb(&self) -> &'static str {
        match self.purpose {
            NameFor::NewFile(..) | NameFor::NewFolder(_) => "Create",
            NameFor::Rename(_) => "Rename",
            NameFor::Duplicate(_) => "Duplicate",
        }
    }

    /// Where the entry named so lies in the content `files`.
    ///
    /// # Errors
    ///
    /// Why the name cannot be given: empty, breaking a path rule, the entry's own, or taken.
    fn target(&self, files: Option<&VirtualFileSystem>) -> Result<VirtualPath, String> {
        if self.name.is_empty() {
            return Err("type a name".to_owned());
        }
        let (folder, name) = match &self.purpose {
            NameFor::NewFile(kind, folder) => {
                (folder.clone(), format!("{}{}", self.name, kind.extension()))
            }
            NameFor::NewFolder(folder) => (folder.clone(), self.name.clone()),
            NameFor::Rename(path) | NameFor::Duplicate(path) => (path.parent(), self.name.clone()),
        };
        let target = folder.join(&name).map_err(|problem| problem.to_string())?;
        if matches!(&self.purpose, NameFor::Rename(path) if *path == target) {
            return Err("type another name".to_owned());
        }
        if files.is_some_and(|files| files.exists(&target)) {
            return Err(format!("`{target}` exists already"));
        }
        Ok(target)
    }

    /// What answering with `target` does.
    fn answer(&self, target: VirtualPath) -> Action {
        match &self.purpose {
            NameFor::NewFile(kind, _) => Action::NewFile(*kind, target),
            NameFor::NewFolder(_) => Action::Content(ContentOp::NewFolder(target)),
            NameFor::Rename(path) => Action::Content(ContentOp::Move(vec![(path.clone(), target)])),
            NameFor::Duplicate(path) => Action::Content(ContentOp::Duplicate {
                from: path.clone(),
                to: target,
            }),
        }
    }
}

/// Asks over the whole window for the name `naming` waits for, if any, in the content of `world`; the answer, once
/// given, goes to `actions`, and the question goes. Escape, or a click beside it, cancels.
pub(super) fn show(ui: &Ui, world: &World, naming: &mut Option<Naming>, actions: &mut Vec<Action>) {
    let Some(asked) = naming else {
        return;
    };
    let target = asked.target(world.resource::<VirtualFileSystem>());
    let mut is_done = false;
    let modal = Modal::new(Id::unique("editor.name_dialog")).show(ui.ctx(), |ui| {
        ui.heading(asked.title());
        let field = ui.add(TextEdit::singleline(&mut asked.name).hint_text("Name"));
        field.request_focus();
        match &target {
            Ok(path) => ui.weak(path.as_str()),
            Err(problem) => ui.colored_label(ui.visuals().error_fg_color, problem),
        };
        // The field keeps the keys while the question is asked: Enter answers it.
        let is_entered = ui.input(|input| input.key_pressed(Key::Enter));
        ui.horizontal(|ui| {
            let button = ui.add_enabled(target.is_ok(), egui::Button::new(asked.verb()));
            if (button.clicked() || is_entered)
                && let Ok(target) = &target
            {
                actions.push(asked.answer(target.clone()));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> VirtualPath {
        VirtualPath::new(text).expect("a valid test path")
    }

    fn named(purpose: NameFor, name: &str) -> Naming {
        Naming {
            purpose,
            name: name.to_owned(),
        }
    }

    #[test]
    fn new_files_go_into_the_folder_shown_with_their_kind_s_extension() {
        let scene = named(NameFor::NewFile(NewFile::Scene, path("levels")), "hole_2");
        let target = scene.target(None).expect("a name");
        assert_eq!(target, path("levels/hole_2.scene.ron"));
        assert_eq!(
            scene.answer(target),
            Action::NewFile(NewFile::Scene, path("levels/hole_2.scene.ron"))
        );
        let prefab = named(
            NameFor::NewFile(NewFile::PrefabOfSelection, VirtualPath::ROOT),
            "lantern",
        );
        assert_eq!(prefab.target(None), Ok(path("lantern.prefab.ron")));
        assert!(
            named(NameFor::NewFolder(VirtualPath::ROOT), "")
                .target(None)
                .is_err()
        );
        assert!(
            named(NameFor::NewFolder(VirtualPath::ROOT), "a/b")
                .target(None)
                .is_err()
        );
    }

    #[test]
    fn a_rename_starts_from_the_name_and_needs_another() {
        let rename = Naming::new(NameFor::Rename(path("scenes/course.scene.ron")));
        assert_eq!(rename.name, "course.scene.ron");
        assert!(rename.target(None).is_err(), "the same name");
        let renamed = named(
            NameFor::Rename(path("scenes/course.scene.ron")),
            "hole.scene.ron",
        );
        let target = renamed.target(None).expect("another name");
        assert_eq!(
            renamed.answer(target),
            Action::Content(ContentOp::Move(vec![(
                path("scenes/course.scene.ron"),
                path("scenes/hole.scene.ron")
            )]))
        );
        let copy = Naming::new(NameFor::Duplicate(path("sprites/cup")));
        assert_eq!(copy.target(None), Ok(path("sprites/cup_copy")));
    }
}
