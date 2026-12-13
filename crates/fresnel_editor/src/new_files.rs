//! Files the editor adds to the game's content: new scenes and prefabs (empty, or of the selected entities), named by
//! the developer, written into the folder the content browser shows; and files opened in the system's own applications (a script in its text
//! editor, a folder in its file manager).

use std::path::{Path, PathBuf};
use std::process::Command;

use fresnel_assets::{VirtualFileSystem, VirtualPath};
use fresnel_ecs::World;

use crate::document::DocumentKind;

/// What a new file of the content is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NewFile {
    /// An empty scene, opened then.
    Scene,
    /// An empty prefab, opened then, to be set up from nothing.
    EmptyPrefab,
    /// A prefab of the selected entities, around the first one's position.
    PrefabOfSelection,
}

impl NewFile {
    /// What the file is once written.
    pub(crate) fn kind(self) -> DocumentKind {
        match self {
            Self::Scene => DocumentKind::Scene,
            Self::EmptyPrefab | Self::PrefabOfSelection => DocumentKind::Prefab,
        }
    }

    /// What the developer calls it.
    pub(crate) fn label(self) -> &'static str {
        self.kind().label()
    }

    /// How a file of this kind ends.
    pub(crate) fn extension(self) -> &'static str {
        self.kind().extension()
    }

    /// Whether the editor opens it once written: an empty file, to fill.
    pub(crate) fn is_opened(self) -> bool {
        self != Self::PrefabOfSelection
    }
}

/// Writes `text` to a new file at `path` of the content of `world`, in the top layer holding its folder; the
/// content sees it at once. Returns where it was written on disk. A file already there is never replaced.
///
/// # Errors
///
/// Why it cannot be written: no content, a file already there, the disk refusing.
pub(crate) fn write(world: &mut World, path: &VirtualPath, text: &str) -> Result<PathBuf, String> {
    world
        .resource_mut::<VirtualFileSystem>()
        .ok_or("the game gave the editor no content")?
        .create_file(path, text.as_bytes())
        .map_err(|problem| problem.to_string())
}

/// Opens the file at `path` of the content of `world` in the system's application for it: a script in the text
/// editor the developer chose for its kind.
///
/// # Errors
///
/// Why it cannot be opened: not in the content, or the system cannot start an application.
pub(crate) fn open_in_system(world: &World, path: &VirtualPath) -> Result<(), String> {
    let file = world
        .resource::<VirtualFileSystem>()
        .ok_or("the game gave the editor no content")?
        .open(path)
        .map_err(|error| error.to_string())?;
    open_physical(file.physical_path())
}

/// Shows the entry at `path` of the content of `world` in the system's file manager: a folder opened, a file's
/// folder for a file. The top layer holding it is shown.
///
/// # Errors
///
/// Why it cannot be shown: not in the content, or the system cannot start its file manager.
pub(crate) fn show_in_system(world: &World, path: &VirtualPath) -> Result<(), String> {
    let physical = world
        .resource::<VirtualFileSystem>()
        .ok_or("the game gave the editor no content")?
        .physical_paths(path)
        .pop()
        .ok_or_else(|| format!("`{path}` is not in the content"))?;
    let folder = if physical.is_dir() {
        physical.as_path()
    } else {
        physical.parent().unwrap_or(&physical)
    };
    open_physical(folder)
}

/// Opens `physical`, a file or a folder on disk, in the system's application for it.
fn open_physical(physical: &Path) -> Result<(), String> {
    let mut command = if cfg!(target_os = "windows") {
        // `start` is a command of the shell: its first quoted argument is a window's title.
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]).arg(physical);
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(physical);
        command
    };
    command
        .spawn()
        .map(drop)
        .map_err(|error| format!("cannot open `{}`: {error}", physical.display()))
}
