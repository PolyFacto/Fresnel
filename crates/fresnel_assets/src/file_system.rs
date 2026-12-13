//! The virtual file system: layers mounted in order, read as one tree.

#[cfg(feature = "dev")]
mod edit;

#[cfg(feature = "dev")]
use std::path::Path;
use std::path::PathBuf;

use fresnel_core::profile_scope;
use fresnel_ecs::Resource;

use crate::index::{Entry, Index};
use crate::layer::Layer;
use crate::{Error, VirtualFile, VirtualPath};

/// Whether an entry is a file or a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A file, read from the highest layer that holds it.
    File,
    /// A directory, whose content is the union of that of every layer.
    Directory,
}

/// An entry of a directory listed by [`VirtualFileSystem::list`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirEntry<'a> {
    /// The entry's full path.
    pub path: &'a VirtualPath,
    /// Whether it is a file or a directory.
    pub kind: EntryKind,
}

/// Game content read through **layers** mounted in order: the game's content first, then each layer (a mod) adds
/// files or overrides those of the layers below.
///
/// A file is read from the highest layer that holds it; a directory lists the entries of every layer. Each layer is
/// scanned once when it is mounted, so [`exists`](Self::exists) and [`list`](Self::list) never touch the disk, and
/// a path must match a name on disk exactly, case included, on every platform. A file added to a layer's directory
/// after it was mounted is not seen, except in development builds, where hot reload scans the layers again when
/// their files change (`ContentWatcher`, with the `dev` feature).
///
/// A resource: the world holds the game's content, which [`update_assets`](crate::update_assets) reads.
#[derive(Debug, Default)]
pub struct VirtualFileSystem {
    /// The mounted layers, in mount order: the last one is on top.
    layers: Vec<Layer>,
    /// Every path of every layer, merged.
    index: Index,
    /// The files that changed since the layers were mounted, in the order hot reload found them: each [`Assets`]
    /// reads the part it has not seen yet, to reload its assets from them. Always empty without hot reload.
    ///
    /// [`Assets`]: crate::Assets
    changes: Vec<VirtualPath>,
    /// The entries moved since the layers were mounted, from where to where, in order: each [`Assets`] gives its
    /// assets loaded from inside one their new paths. Always empty without the `dev` feature.
    ///
    /// [`Assets`]: crate::Assets
    moves: Vec<(VirtualPath, VirtualPath)>,
}

impl Resource for VirtualFileSystem {}

impl VirtualFileSystem {
    /// A virtual file system with no layer: only the empty root directory exists.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Mounts the directory `root` as a new layer on top of the others, under `name`, shown in messages (`base`, or
    /// a mod's name).
    ///
    /// Entries content could not name the same way on every platform are left out with a warning naming them: names
    /// breaking a [`PathRule`](crate::PathRule) or that are not valid Unicode, names differing from another of the
    /// same directory only by case, and links. A path that is a file in one layer and a directory in another is
    /// taken from the upper layer, with a warning.
    ///
    /// # Errors
    ///
    /// [`Error::Mount`] if `root`, or a directory inside it, cannot be read. The virtual file system is then left
    /// as it was.
    pub fn mount_directory(
        &mut self,
        name: impl Into<String>,
        root: impl Into<PathBuf>,
    ) -> Result<(), Error> {
        profile_scope!("assets.vfs.mount");
        let layer = Layer::new(name.into(), root.into());
        let entries = layer.scan()?;
        fresnel_core::info!(
            "mounted layer `{}` from `{}`: {} files and directories",
            layer.name(),
            layer.root().display(),
            entries.len()
        );
        self.layers.push(layer);
        self.index
            .merge(&self.layers, self.layers.len() - 1, entries);
        Ok(())
    }

    /// Whether a file or a directory lies at `path` in any layer. The root always exists.
    #[must_use]
    pub fn exists(&self, path: &VirtualPath) -> bool {
        self.index.get(path).is_some()
    }

    /// The file at `path`, in the highest layer that holds it, to read now or later, on any thread.
    ///
    /// # Errors
    ///
    /// - [`Error::NotFound`] if no layer holds `path`.
    /// - [`Error::NotAFile`] if `path` is a directory.
    pub fn open(&self, path: &VirtualPath) -> Result<VirtualFile, Error> {
        match self.index.get(path) {
            Some(Entry::File { layer }) => {
                let layer = &self.layers[layer];
                Ok(VirtualFile::new(
                    path.clone(),
                    layer.name().to_owned(),
                    layer.physical_path(path),
                ))
            }
            Some(Entry::Directory) => Err(Error::NotAFile { path: path.clone() }),
            None => Err(Error::NotFound { path: path.clone() }),
        }
    }

    /// The bytes of the file at `path`, read from the highest layer that holds it.
    ///
    /// # Errors
    ///
    /// - [`Error::NotFound`] if no layer holds `path`.
    /// - [`Error::NotAFile`] if `path` is a directory.
    /// - [`Error::Read`] if the file cannot be read from its layer, for instance if it was deleted from the disk.
    pub fn read(&self, path: &VirtualPath) -> Result<Vec<u8>, Error> {
        self.open(path)?.read()
    }

    /// Every file that changed since the layers were mounted, in the order hot reload found them, repeated if it
    /// changed again.
    pub(crate) fn changes(&self) -> &[VirtualPath] {
        &self.changes
    }

    /// Every entry moved since the layers were mounted, from where to where, in order.
    pub(crate) fn moves(&self) -> &[(VirtualPath, VirtualPath)] {
        &self.moves
    }

    /// The directory on disk of each layer, in mount order: the last one is on top. Tools writing new content (the
    /// editor) write into one of them.
    #[cfg(feature = "dev")]
    pub fn layer_roots(&self) -> impl DoubleEndedIterator<Item = &Path> {
        self.layers.iter().map(Layer::root)
    }

    /// Scans every layer again, after the entries `touched` on disk (files or directories, as paths starting with
    /// a layer's directory, spelled as it was mounted) changed, and returns the virtual paths of the files that
    /// changed. Every [`Assets`](crate::Assets) reloads those it holds at its next update.
    ///
    /// A file changed if it was added, removed, or is now read from another layer, or if it was touched in the
    /// layer it is read from: a file touched in a layer that a higher one overrides changes nothing.
    ///
    /// [`ContentWatcher`](crate::ContentWatcher) calls it after each burst of changes it sees on disk.
    ///
    /// # Errors
    ///
    /// [`Error::Mount`] if a directory of a layer cannot be read: nothing changes.
    #[cfg(feature = "dev")]
    pub fn refresh(&mut self, touched: &[PathBuf]) -> Result<&[VirtualPath], Error> {
        profile_scope!("assets.vfs.refresh");
        let index = Index::scan(&self.layers)?;
        let mut changed = self.index.changed_files(&index);
        for physical in touched {
            for (position, layer) in self.layers.iter().enumerate() {
                if let Some(path) = layer.virtual_path(physical)
                    && index.get(&path) == Some(Entry::File { layer: position })
                {
                    changed.insert(path);
                }
            }
        }
        self.index = index;
        let first_new = self.changes.len();
        self.changes.extend(changed);
        Ok(&self.changes[first_new..])
    }

    /// The entries lying directly in the directory at `path`, across every layer, sorted by path, each listed once.
    ///
    /// # Errors
    ///
    /// - [`Error::NotFound`] if no layer holds `path`.
    /// - [`Error::NotADirectory`] if `path` is a file.
    pub fn list(&self, path: &VirtualPath) -> Result<impl Iterator<Item = DirEntry<'_>>, Error> {
        match self.index.get(path) {
            Some(Entry::Directory) => {
                Ok(self.index.children(path).map(|(child, entry)| DirEntry {
                    path: child,
                    kind: entry.kind(),
                }))
            }
            Some(Entry::File { .. }) => Err(Error::NotADirectory { path: path.clone() }),
            None => Err(Error::NotFound { path: path.clone() }),
        }
    }
}
