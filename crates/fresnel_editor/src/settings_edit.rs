//! Settings files being edited, apart from the scene: the game's project settings (ADR 0071) and a sprite's pack
//! settings (ADR 0072). Each is a copy of its file as last saved, and as edited in its panel; saving writes the
//! file as it is written by hand. Nothing changes in the editor's world: the project settings are read when the
//! game and the editor open (ADR 0036), the pack settings when the tools render and pack the sprite.

use std::env;
use std::path::{Path, PathBuf};

use fresnel_assets::{
    Error, PackSettings, ProjectFile, SettingsFile, SettingsProblem, VirtualPath, simplified_path,
};

/// A settings file being edited.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingsEdit<F> {
    /// The file on disk.
    path: PathBuf,
    /// The settings as the file holds them.
    saved: F,
    /// The settings as edited, which the panel changes.
    pub(crate) edited: F,
}

/// The game's project settings being edited.
pub(crate) type ProjectEdit = SettingsEdit<ProjectFile>;

impl<F: SettingsFile> SettingsEdit<F> {
    /// Starts editing the settings file at `path`, as it holds them.
    ///
    /// # Errors
    ///
    /// Why it cannot be read: not there (for the project settings: a model's pack settings start from the
    /// defaults), not RON, a setting the file cannot have. Values out of their range are read, for the panel to
    /// name them.
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        let saved = F::read(path)?;
        Ok(Self {
            path: path.to_owned(),
            edited: saved.clone(),
            saved,
        })
    }

    /// The file on disk.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The settings as the file holds them.
    pub(crate) fn saved(&self) -> &F {
        &self.saved
    }

    /// Whether the edited settings differ from the file's.
    pub(crate) fn is_changed(&self) -> bool {
        self.edited != self.saved
    }

    /// Why the edited `setting` is refused, if it is: loading would refuse it.
    pub(crate) fn problem(&self, setting: F::Setting) -> Option<SettingsProblem<F::Setting>> {
        self.edited.problem(setting)
    }

    /// Whether the edited settings can be saved: changed, and every one of them valid.
    pub(crate) fn can_save(&self) -> bool {
        self.is_changed() && self.edited.first_problem().is_none()
    }

    /// Writes the edited settings to the file, which then holds them.
    ///
    /// # Errors
    ///
    /// A setting out of its range, or the disk refusing: the file is then left as it was.
    pub(crate) fn save(&mut self) -> Result<(), Error> {
        self.edited.save(&self.path)?;
        self.saved = self.edited.clone();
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
        command_path(path)
    )
}

/// `path` as a command typed in the working directory takes it: from there if it lies under it, simplified, in
/// quotes if it holds a space.
fn command_path(path: &Path) -> String {
    let path = simplified_path(path);
    let from_here = env::current_dir()
        .ok()
        .and_then(|here| path.strip_prefix(here).ok().map(Path::to_path_buf))
        .unwrap_or(path);
    let shown = from_here.display().to_string();
    if shown.contains(char::is_whitespace) {
        format!("\"{shown}\"")
    } else {
        shown
    }
}

/// A sprite's pack settings being edited.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PackEdit {
    /// The settings, next to the sprite's model.
    pub(crate) settings: SettingsEdit<PackSettings>,
    /// The sprite they are the settings of.
    pub(crate) sprite: PackedSpriteFiles,
}

/// Where a packed sprite comes from and goes to: what the commands applying its pack settings need.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PackedSpriteFiles {
    /// The packed sprite's description, in the content.
    pub(crate) description: VirtualPath,
    /// The Blender model the sprite is rendered from, on disk.
    pub(crate) model: PathBuf,
    /// The directory the sprite is packed into, on disk.
    pub(crate) packed: PathBuf,
    /// The game's project settings file.
    pub(crate) project_file: PathBuf,
    /// Directions the project renders sprites from, which the sprite takes unless its settings say otherwise.
    pub(crate) project_directions: u32,
}

impl PackedSpriteFiles {
    /// What a change of `settings`, the sprite's, means: the sprite takes them once packed again, and rendered
    /// again first if its directions or what casts its shadows change.
    pub(crate) fn changes_notice(&self, settings: &SettingsEdit<PackSettings>) -> String {
        let project = command_path(&self.project_file);
        let pack = format!(
            "The sprite takes these settings once packed again (`fresnel_tools pack <rendered directory> \
             --output {} --project {project}`).",
            command_path(&self.packed)
        );
        let (edited, saved) = (&settings.edited, settings.saved());
        let directions = |settings: &PackSettings| settings.directions_or(self.project_directions);
        let rendered = match (
            directions(edited) != directions(saved),
            edited.shadow != saved.shadow,
        ) {
            (false, false) => return pack,
            (true, false) => "directions",
            (false, true) => "shadows",
            (true, true) => "directions and shadows",
        };
        format!(
            "Render it again first, for its {rendered} (`fresnel_tools render {} --output <rendered directory> \
             --project {project}`). {pack}",
            command_path(&self.model)
        )
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fresnel_assets::{PackSetting, Setting, ShadowCasting};

    use super::*;

    /// A settings file named `name` in a directory of its own, written with `text`.
    fn settings_file(test: &str, name: &str, text: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(test);
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).expect("a temporary directory");
        let path = directory.join(name);
        fs::write(&path, text).expect("written");
        path
    }

    #[test]
    fn edited_settings_are_saved_once_changed_and_valid() {
        let path = settings_file(
            "fresnel_editor_project_saved",
            "project.ron",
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
        let path = settings_file(
            "fresnel_editor_project_out_of_range",
            "project.ron",
            "(pixels_per_meter: 0.0)",
        );
        let edit = ProjectEdit::open(&path).expect("the file is RON");
        assert!(edit.problem(Setting::PixelsPerMeter).is_some());
        assert!(edit.problem(Setting::CameraElevation).is_none());
        remove_directory(&path);
    }

    /// The pack settings of `post.blend`, in a directory of its own, written with `text`.
    fn pack_edit(test: &str, text: &str) -> PackEdit {
        let path = settings_file(test, "post.pack.ron", text);
        PackEdit {
            settings: SettingsEdit::open(&path).expect("the file is valid"),
            sprite: PackedSpriteFiles {
                description: VirtualPath::new("sprites/post/sprite.ron").expect("valid"),
                model: path.with_file_name("post.blend"),
                packed: PathBuf::from("content/sprites/post"),
                project_file: PathBuf::from("project.ron"),
                project_directions: 8,
            },
        }
    }

    #[test]
    fn a_sprites_settings_are_saved_next_to_its_model() {
        let mut edit = pack_edit("fresnel_editor_pack_saved", "(mipmaps: 1)");
        edit.settings.edited.mipmaps = 3;
        assert!(edit.settings.problem(PackSetting::Mipmaps).is_some());
        assert!(!edit.settings.can_save());
        edit.settings.edited.mipmaps = 0;
        assert!(edit.settings.can_save());
        edit.settings.save().expect("the settings are valid");
        let saved = PackSettings::load(edit.settings.path()).expect("saved valid");
        assert_eq!(saved.mipmaps, 0);
        remove_directory(edit.settings.path());
    }

    #[test]
    fn a_change_of_what_casts_the_shadows_asks_for_a_render_first() {
        let mut edit = pack_edit("fresnel_editor_pack_shadow_notice", "()");
        edit.settings.edited.shadow = ShadowCasting::Collision;
        let notice = edit.sprite.changes_notice(&edit.settings);
        assert!(notice.contains("for its shadows"), "{notice}");
        assert!(notice.contains("fresnel_tools render"), "{notice}");
        edit.settings.edited.directions = Some(4);
        let notice = edit.sprite.changes_notice(&edit.settings);
        assert!(
            notice.contains("for its directions and shadows"),
            "{notice}"
        );
        remove_directory(edit.settings.path());
    }

    #[test]
    fn a_change_of_directions_asks_for_a_render_first() {
        let mut edit = pack_edit("fresnel_editor_pack_notice", "()");
        edit.settings.edited.mipmaps = 0;
        let notice = edit.sprite.changes_notice(&edit.settings);
        assert!(notice.contains("fresnel_tools pack"), "{notice}");
        assert!(!notice.contains("fresnel_tools render"), "{notice}");

        edit.settings.edited.directions = Some(8);
        assert!(
            !edit
                .sprite
                .changes_notice(&edit.settings)
                .contains("fresnel_tools render"),
            "8 directions are the project's"
        );
        edit.settings.edited.directions = Some(4);
        let notice = edit.sprite.changes_notice(&edit.settings);
        assert!(notice.contains("fresnel_tools render"), "{notice}");
        assert!(notice.contains("post.blend"), "{notice}");
        remove_directory(edit.settings.path());
    }

    #[test]
    fn a_model_without_settings_opens_on_the_defaults() {
        let directory = std::env::temp_dir().join("fresnel_editor_pack_none");
        let edit = SettingsEdit::<PackSettings>::open(&directory.join("none.pack.ron"))
            .expect("no file is the defaults");
        assert_eq!(edit.edited, PackSettings::default());
    }

    /// Removes the directory of the file at `path`, made by [`settings_file`].
    fn remove_directory(path: &Path) {
        if let Some(directory) = path.parent() {
            let _ = fs::remove_dir_all(directory);
        }
    }
}
