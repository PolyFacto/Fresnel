//! The game's project settings being edited (ADR 0071): a copy of its `project.ron` as last saved, and as edited in
//! the panel. Saving writes the file as it is written by hand; nothing changes in the editor's world, which reads
//! the settings when it opens, as the game does (ADR 0036).

use std::path::{Path, PathBuf};

use fresnel_assets::{Error, ProjectFile, Setting, SettingsProblem};

/// The project settings file being edited.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProjectEdit {
    /// The file on disk.
    path: PathBuf,
    /// The settings as the file holds them.
    saved: ProjectFile,
    /// The settings as edited, which the panel changes.
    pub(crate) edited: ProjectFile,
}

impl ProjectEdit {
    /// Starts editing the project settings file at `path`, as it holds them.
    ///
    /// # Errors
    ///
    /// Why it cannot be read: not there, not RON, a setting the file cannot have. Values out of their range are
    /// read, for the panel to name them.
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        let saved = ProjectFile::read(path)?;
        Ok(Self {
            path: path.to_owned(),
            saved,
            edited: saved,
        })
    }

    /// The file on disk.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the edited settings differ from the file's: every setting describes how the sprites were rendered,
    /// so any change means rendering them all again.
    pub(crate) fn is_changed(&self) -> bool {
        self.edited != self.saved
    }

    /// Why the edited `setting` is refused, if it is: loading would refuse it.
    pub(crate) fn problem(&self, setting: Setting) -> Option<SettingsProblem> {
        self.edited.problem(setting)
    }

    /// Whether the edited settings can be saved: changed, and every one of them valid.
    pub(crate) fn can_save(&self) -> bool {
        self.is_changed() && self.edited.settings().is_ok()
    }

    /// Writes the edited settings to the file, which then holds them.
    ///
    /// # Errors
    ///
    /// A setting out of its range, or the disk refusing: the file is then left as it was.
    pub(crate) fn save(&mut self) -> Result<(), Error> {
        self.edited.save(&self.path)?;
        self.saved = self.edited;
        Ok(())
    }
}

/// What a change of the project settings at `path` means: every sprite must be rendered again with them, and the
/// game and the editor read them when they open.
pub(crate) fn render_again_notice(path: &Path) -> String {
    format!(
        "Every sprite was rendered with the settings saved: render them all again with these \
         (`fresnel_tools render … --project {}`), and pack them. The game and the editor read the settings when \
         they open.",
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A project settings file in a directory of its own, written with `text`.
    fn project_file(test: &str, text: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(test);
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).expect("a temporary directory");
        let path = directory.join("project.ron");
        fs::write(&path, text).expect("written");
        path
    }

    #[test]
    fn edited_settings_are_saved_once_changed_and_valid() {
        let path = project_file(
            "fresnel_editor_project_saved",
            "// The kit's settings.\n(sprite_directions: 4)\n",
        );
        let mut edit = ProjectEdit::open(&path).expect("the file is valid");
        assert!(!edit.can_save(), "nothing changed");

        edit.edited.camera_elevation_deg = 95.0;
        assert!(edit.is_changed());
        assert!(edit.problem(Setting::CameraElevation).is_some());
        assert!(!edit.can_save(), "95° is refused");
        assert!(edit.save().is_err());

        edit.edited.camera_elevation_deg = 35.0;
        assert!(edit.problem(Setting::CameraElevation).is_none());
        assert!(edit.can_save());
        edit.save().expect("the settings are valid");
        assert!(!edit.is_changed(), "the file holds them");
        assert_eq!(ProjectEdit::open(&path).expect("saved valid"), edit);
        let text = fs::read_to_string(&path).expect("saved");
        assert!(text.starts_with("// The kit's settings.\n"), "{text}");
        remove_directory(&path);
    }

    #[test]
    fn a_file_holding_a_value_out_of_range_opens_naming_it() {
        let path = project_file(
            "fresnel_editor_project_out_of_range",
            "(pixels_per_meter: 0.0)",
        );
        let edit = ProjectEdit::open(&path).expect("the file is RON");
        assert!(edit.problem(Setting::PixelsPerMeter).is_some());
        assert!(edit.problem(Setting::CameraElevation).is_none());
        remove_directory(&path);
    }

    /// Removes the directory of the file at `path`, made by [`project_file`].
    fn remove_directory(path: &Path) {
        if let Some(directory) = path.parent() {
            let _ = fs::remove_dir_all(directory);
        }
    }
}
