//! Files the editor adds to the game's content: new scenes and prefabs, named by the developer, written next to
//! the open scene (in the layer of the content it was read from); and scripts, opened in the system's own text
//! editor.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use fresnel_assets::{VirtualFileSystem, VirtualPath};
use fresnel_ecs::World;

use crate::document::{PREFAB_EXTENSION, SCENE_EXTENSION};

/// What a new file of the content is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NewFile {
    Scene,
    Prefab,
}

impl NewFile {
    /// What the developer calls it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Prefab => "prefab",
        }
    }

    /// Where a file of this kind called `name` lies in the content: `scenes/<name>.scene.ron`,
    /// `prefabs/<name>.prefab.ron`.
    ///
    /// # Errors
    ///
    /// Why `name` cannot name a file of the content: empty, or breaking a path rule.
    pub(crate) fn path(self, name: &str) -> Result<VirtualPath, String> {
        if name.is_empty() {
            return Err("type a name".to_owned());
        }
        let (directory, extension) = match self {
            Self::Scene => ("scenes", SCENE_EXTENSION),
            Self::Prefab => ("prefabs", PREFAB_EXTENSION),
        };
        VirtualPath::new(format!("{directory}/{name}{extension}"))
            .map_err(|problem| problem.to_string())
    }
}

/// Writes `text` to a new file at `path` of the content of `world`, next to the scene at `beside` if given (in the
/// layer of the content it was read from), otherwise in the content's top layer; the content sees it at once.
/// Returns where it was written on disk. A file already there is never replaced.
///
/// # Errors
///
/// Why it cannot be written: no content, a file already there, the disk refusing.
pub(crate) fn write(
    world: &mut World,
    beside: Option<&VirtualPath>,
    path: &VirtualPath,
    text: &str,
) -> Result<PathBuf, String> {
    let files = world
        .resource_mut::<VirtualFileSystem>()
        .ok_or("the game gave the editor no content")?;
    if files.exists(path) {
        return Err(format!("`{path}` exists already"));
    }
    let root = layer_root(files, beside).ok_or("the content has no layer to write into")?;
    let physical = path
        .as_str()
        .split('/')
        .fold(root, |directory, name| directory.join(name));
    if let Some(directory) = physical.parent() {
        fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&physical)
        .map_err(|error| format!("cannot write `{}`: {error}", physical.display()))?;
    file.write_all(text.as_bytes())
        .map_err(|error| format!("cannot write `{}`: {error}", physical.display()))?;
    files
        .refresh(std::slice::from_ref(&physical))
        .map_err(|error| error.to_string())?;
    Ok(physical)
}

/// The directory on disk of the layer the file at `beside` is read from, if given and found; otherwise of the
/// content's top layer.
fn layer_root(files: &VirtualFileSystem, beside: Option<&VirtualPath>) -> Option<PathBuf> {
    let read_from = beside
        .and_then(|path| Some((path, files.open(path).ok()?)))
        .and_then(|(path, file)| {
            let depth = path.as_str().split('/').count();
            file.physical_path()
                .ancestors()
                .nth(depth)
                .map(Path::to_path_buf)
        });
    read_from.or_else(|| files.layer_roots().next_back().map(Path::to_path_buf))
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
    let physical = file.physical_path();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_files_are_named_by_kind() {
        assert_eq!(
            NewFile::Scene
                .path("hole_2")
                .map(|path| path.as_str().to_owned()),
            Ok("scenes/hole_2.scene.ron".to_owned())
        );
        assert_eq!(
            NewFile::Prefab
                .path("lantern")
                .map(|path| path.as_str().to_owned()),
            Ok("prefabs/lantern.prefab.ron".to_owned())
        );
        assert!(NewFile::Scene.path("").is_err());
        assert!(NewFile::Prefab.path("a/../b").is_err());
    }

    #[test]
    fn a_new_file_goes_beside_the_open_scene_and_never_replaces_one() {
        let root = std::env::temp_dir().join("fresnel_editor_new_files");
        let _ = fs::remove_dir_all(&root);
        let (low, high) = (root.join("kit"), root.join("hole"));
        fs::create_dir_all(low.join("scenes")).expect("a temporary directory");
        fs::create_dir_all(&high).expect("a temporary directory");
        fs::write(low.join("scenes/course.scene.ron"), "(entities: {})").expect("written");
        let mut files = VirtualFileSystem::new();
        files.mount_directory("kit", &low).expect("mounted");
        files.mount_directory("hole", &high).expect("mounted");
        let mut world = World::new();
        world.insert_resource(files);
        let course = VirtualPath::new("scenes/course.scene.ron").expect("a path");
        let lantern = NewFile::Prefab.path("lantern").expect("a name");
        let written = write(&mut world, Some(&course), &lantern, "(entities: {})").expect("new");
        assert_eq!(written, low.join("prefabs").join("lantern.prefab.ron"));
        let files = world.resource::<VirtualFileSystem>().expect("inserted");
        assert!(files.exists(&lantern), "seen at once");
        assert!(
            write(&mut world, Some(&course), &lantern, "").is_err(),
            "never replaced"
        );
        let hole = NewFile::Scene.path("hole").expect("a name");
        let top = write(&mut world, None, &hole, "(entities: {})").expect("new");
        assert_eq!(top, high.join("scenes").join("hole.scene.ron"));
        let _ = fs::remove_dir_all(&root);
    }
}
