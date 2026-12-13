//! The document being edited, a scene or a prefab: opened from the game's content, saved back to its file. A prefab is
//! a file in the scene's form (ADR 0069), opened as a scene whose origin is the world's: its entities' positions are
//! already relative to the point it is placed at.

use std::fmt;
use std::fs;
use std::io;
use std::path::PathBuf;

use fresnel_assets::{
    Assets, EntryKind, Handle, Scene, SceneSpawner, VirtualFileSystem, VirtualPath, despawn_scene,
    save_scene,
};
use fresnel_core::{error, info};
use fresnel_ecs::World;

use crate::references::Move;

/// How scene files end (ADR 0040).
pub(crate) const SCENE_EXTENSION: &str = ".scene.ron";
/// How prefab files end (ADR 0069).
pub(crate) const PREFAB_EXTENSION: &str = ".prefab.ron";

/// What a document is: a scene, or a prefab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocumentKind {
    /// A level, which plays.
    Scene,
    /// Entities placed as copies in scenes, around its origin.
    Prefab,
}

impl DocumentKind {
    /// The kind of the file at `path`, by how it ends: a prefab's, or a scene's.
    pub(crate) fn of(path: &VirtualPath) -> Self {
        if path.as_str().ends_with(PREFAB_EXTENSION) {
            Self::Prefab
        } else {
            Self::Scene
        }
    }

    /// What the developer calls it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Prefab => "prefab",
        }
    }

    /// How a file of this kind ends.
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Scene => SCENE_EXTENSION,
            Self::Prefab => PREFAB_EXTENSION,
        }
    }
}

/// The scene, or the prefab, open in the editor, if any.
#[derive(Debug, Default)]
pub(crate) struct Document {
    open: Option<OpenScene>,
}

/// A scene, or a prefab, opened from the content.
#[derive(Debug)]
struct OpenScene {
    scene: Handle<Scene>,
    path: VirtualPath,
}

/// Why a scene could not be saved.
#[derive(Debug)]
pub(crate) enum SaveError {
    /// Its entities cannot be written as a scene file.
    Scene(fresnel_assets::Error),
    /// The game gave the editor no content.
    NoContent,
    /// Its file cannot be found in the content.
    File(fresnel_assets::Error),
    /// The file cannot be written.
    Write { path: PathBuf, source: io::Error },
}

impl fmt::Display for SaveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scene(source) | Self::File(source) => write!(formatter, "{source}"),
            Self::NoContent => write!(formatter, "the game gave the editor no content"),
            Self::Write { path, source } => {
                write!(formatter, "cannot write `{}`: {source}", path.display())
            }
        }
    }
}

impl Document {
    /// The open document, as a scene (a prefab's entities spawn as a scene's), and its path in the content.
    pub(crate) fn scene(&self) -> Option<(Handle<Scene>, &VirtualPath)> {
        self.open.as_ref().map(|open| (open.scene, &open.path))
    }

    /// What the open document is, if one is open.
    pub(crate) fn kind(&self) -> Option<DocumentKind> {
        self.open.as_ref().map(|open| DocumentKind::of(&open.path))
    }

    /// Whether the open document is a prefab.
    pub(crate) fn is_prefab(&self) -> bool {
        self.kind() == Some(DocumentKind::Prefab)
    }

    /// Opens the scene, or the prefab, at `path` of the world's content, closing the document open: its entities
    /// are despawned, and those of the new one appear once its file is loaded. Logs an error if the world holds no
    /// content.
    pub(crate) fn open(&mut self, world: &mut World, path: VirtualPath) {
        if let Some(open) = self.open.take() {
            despawn_scene(world, open.scene);
        }
        let mut scenes = world.remove_resource::<Assets<Scene>>().unwrap_or_default();
        let Some(files) = world.resource::<VirtualFileSystem>() else {
            world.insert_resource(scenes);
            error!(
                "cannot open the {} `{path}`: the game gave the editor no content",
                DocumentKind::of(&path).label()
            );
            return;
        };
        let scene = scenes.load(files, &path);
        world.insert_resource(scenes);
        spawn(world, scene);
        info!("{} `{path}` opened", DocumentKind::of(&path).label());
        self.open = Some(OpenScene { scene, path });
    }

    /// Follows `moves` of entries of the content, made in order: the open document, moved, is edited at its new
    /// path.
    pub(crate) fn follow_moves(&mut self, moves: &[Move]) {
        let Some(open) = &mut self.open else {
            return;
        };
        for (from, to) in moves {
            if let Some(moved) = open.path.moved(from, to) {
                open.path = moved;
            }
        }
    }

    /// Writes the open document's entities, as they are in `world`, to its file, in the layer of the content it was
    /// read from; returns where. Nothing happens without an open document. A prefab is written as a scene is: its
    /// entities keep their numbers, which placing it gives new ones anyway, so that the history and the selection
    /// survive its saves.
    ///
    /// # Errors
    ///
    /// [`SaveError`] if the entities cannot be written as a scene, or the file cannot be found or written.
    pub(crate) fn save(&self, world: &World) -> Result<Option<PathBuf>, SaveError> {
        let Some(open) = &self.open else {
            return Ok(None);
        };
        let text = save_scene(world, open.scene).map_err(SaveError::Scene)?;
        let files = world
            .resource::<VirtualFileSystem>()
            .ok_or(SaveError::NoContent)?;
        let file = files.open(&open.path).map_err(SaveError::File)?;
        let path = file.physical_path().to_owned();
        fs::write(&path, text).map_err(|source| SaveError::Write {
            path: path.clone(),
            source,
        })?;
        Ok(Some(path))
    }
}

/// Asks the scene spawner of `world` to spawn `scene`, giving it one if it has none.
pub(crate) fn spawn(world: &mut World, scene: Handle<Scene>) {
    let mut spawner = world.remove_resource::<SceneSpawner>().unwrap_or_default();
    spawner.spawn(scene);
    world.insert_resource(spawner);
}

/// Every scene file of the content `files`, by path.
pub(crate) fn scene_paths(files: &VirtualFileSystem) -> Vec<VirtualPath> {
    files_ending_with(files, SCENE_EXTENSION)
}

/// Every file of the content `files` whose path ends with `suffix`, by path.
pub(crate) fn files_ending_with(files: &VirtualFileSystem, suffix: &str) -> Vec<VirtualPath> {
    files_inside(files, &VirtualPath::ROOT, suffix)
}

/// Every file inside the directory at `directory` of the content `files`, at any depth, whose path ends with
/// `suffix`, by path.
pub(crate) fn files_inside(
    files: &VirtualFileSystem,
    directory: &VirtualPath,
    suffix: &str,
) -> Vec<VirtualPath> {
    let mut found = Vec::new();
    let mut directories = vec![directory.clone()];
    while let Some(directory) = directories.pop() {
        let Ok(entries) = files.list(&directory) else {
            continue;
        };
        for entry in entries {
            match entry.kind {
                EntryKind::Directory => directories.push(entry.path.clone()),
                EntryKind::File if entry.path.as_str().ends_with(suffix) => {
                    found.push(entry.path.clone());
                }
                EntryKind::File => {}
            }
        }
    }
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> VirtualPath {
        VirtualPath::new(text).expect("a valid test path")
    }

    #[test]
    fn without_an_open_scene_nothing_is_saved() {
        let document = Document::default();
        assert!(document.scene().is_none());
        assert!(matches!(document.save(&World::new()), Ok(None)));
    }

    #[test]
    fn a_document_is_a_prefab_by_its_file_s_end() {
        assert_eq!(
            DocumentKind::of(&path("prefabs/lantern.prefab.ron")),
            DocumentKind::Prefab
        );
        assert_eq!(
            DocumentKind::of(&path("scenes/course.scene.ron")),
            DocumentKind::Scene
        );
        let mut document = Document::default();
        assert_eq!(document.kind(), None);
        let (mut world, _) = crate::test_support::scene_world("(entities: {})", |_| {});
        document.open(&mut world, path("prefabs/lantern.prefab.ron"));
        assert!(document.is_prefab());
    }

    #[test]
    fn a_scene_opened_without_content_stays_closed() {
        let mut document = Document::default();
        let mut world = World::new();
        document.open(&mut world, path("scenes/course.scene.ron"));
        assert!(document.scene().is_none());
    }
}
