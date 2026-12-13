//! Changes tools make to the content (the editor's content browser), in development builds: entries made, moved,
//! copied and removed through the file system, in every layer holding them, the layers scanned again at once.
//!
//! An entry is changed in **every layer holding it**, never carried from one layer to another: a file a higher
//! layer overrides moves with its override, and an entry left behind in a lower layer would show again at its old
//! path. A new entry goes into the top layer holding its directory.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::VirtualFileSystem;
use crate::{Error, VirtualPath};

impl VirtualFileSystem {
    /// Where the entry at `path` lies on disk, in each layer holding it, from the bottom layer up: none if no layer
    /// holds it.
    #[must_use]
    pub fn physical_paths(&self, path: &VirtualPath) -> Vec<PathBuf> {
        self.layers
            .iter()
            .map(|layer| layer.physical_path(path))
            .filter(|physical| is_on_disk(physical))
            .collect()
    }

    /// Writes `bytes` to a new file at `path`, in the top layer holding its directory (or the nearest of its
    /// ancestors, the directories missing made); the virtual file system sees it at once. Returns where it lies
    /// on disk.
    ///
    /// # Errors
    ///
    /// - [`Error::Exists`] if an entry lies at `path` already.
    /// - [`Error::NotFound`] if no layer is mounted.
    /// - [`Error::Change`] if the file cannot be written.
    pub fn create_file(&mut self, path: &VirtualPath, bytes: &[u8]) -> Result<PathBuf, Error> {
        self.check_free(path, None)?;
        let physical = self.new_entry_path(path)?;
        if let Some(directory) = physical.parent() {
            fs::create_dir_all(directory).map_err(|source| change(directory, source))?;
        }
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&physical)
            .and_then(|mut file| file.write_all(bytes))
            .map_err(|source| change(&physical, source))?;
        self.refresh(std::slice::from_ref(&physical))?;
        Ok(physical)
    }

    /// Makes a new directory at `path`, in the top layer holding its parent (or the nearest of its ancestors);
    /// the virtual file system sees it at once. Returns where it lies on disk.
    ///
    /// # Errors
    ///
    /// As [`create_file`](Self::create_file).
    pub fn create_directory(&mut self, path: &VirtualPath) -> Result<PathBuf, Error> {
        self.check_free(path, None)?;
        let physical = self.new_entry_path(path)?;
        fs::create_dir_all(&physical).map_err(|source| change(&physical, source))?;
        self.refresh(std::slice::from_ref(&physical))?;
        Ok(physical)
    }

    /// Moves the file or directory at `from` to `to`, in every layer holding it, making the directories `to` needs;
    /// the virtual file system sees it at once, and every [`Assets`](crate::Assets) store gives the assets it loaded
    /// from there their new paths at its next update, under the same handles. A rename is a move within the same
    /// directory, its name's case alone changed included.
    ///
    /// If a layer's entry cannot be moved, those of the layers already moved go back: nothing changes.
    ///
    /// # Errors
    ///
    /// - [`Error::NotFound`] if no layer holds `from`, or `from` is the root.
    /// - [`Error::IntoItself`] if `to` lies inside `from`.
    /// - [`Error::Exists`] if another entry lies at `to` already.
    /// - [`Error::Change`] if an entry cannot be moved on disk.
    pub fn move_entry(&mut self, from: &VirtualPath, to: &VirtualPath) -> Result<(), Error> {
        if from == to {
            return Ok(());
        }
        let pairs = self.layer_pairs(from, to)?;
        self.check_free(to, Some(from))?;
        let mut moved: Vec<&(PathBuf, PathBuf)> = Vec::with_capacity(pairs.len());
        for pair in &pairs {
            let (source, target) = pair;
            let result = target
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::rename(source, target));
            if let Err(source_error) = result {
                for (source, target) in moved.into_iter().rev() {
                    // Back where it was: the move failed as a whole.
                    let _ = fs::rename(target, source);
                }
                return Err(change(source, source_error));
            }
            moved.push(pair);
        }
        let touched: Vec<PathBuf> = pairs
            .into_iter()
            .flat_map(|(source, target)| [source, target])
            .collect();
        self.refresh(&touched)?;
        self.moves.push((from.clone(), to.clone()));
        Ok(())
    }

    /// Copies the file or directory at `from` to `to`, in every layer holding it; the virtual file system sees the
    /// copy at once. If a layer's entry cannot be copied, the copies already made are removed.
    ///
    /// # Errors
    ///
    /// As [`move_entry`](Self::move_entry); [`Error::IntoItself`] if `to` is `from`.
    pub fn copy_entry(&mut self, from: &VirtualPath, to: &VirtualPath) -> Result<(), Error> {
        let pairs = self.layer_pairs(from, to)?;
        self.check_free(to, None)?;
        for (done, (source, target)) in pairs.iter().enumerate() {
            if let Err(error) = copy_recursively(source, target) {
                for (_, target) in &pairs[..=done] {
                    // Copies of a failed copy: nothing else lies there, `to` was free.
                    let _ = remove_recursively(target);
                }
                return Err(error);
            }
        }
        let touched: Vec<PathBuf> = pairs.into_iter().map(|(_, target)| target).collect();
        self.refresh(&touched)?;
        Ok(())
    }

    /// Removes the file or directory at `path`, with what it holds, from every layer holding it, for good; the
    /// virtual file system sees it at once. A layer whose entry cannot be removed stops the removal: the layers
    /// below keep theirs.
    ///
    /// # Errors
    ///
    /// - [`Error::NotFound`] if no layer holds `path`, or `path` is the root.
    /// - [`Error::Change`] if an entry cannot be removed from the disk.
    pub fn remove_entry(&mut self, path: &VirtualPath) -> Result<(), Error> {
        let physical = self.held_entry(path)?;
        for entry in physical.iter().rev() {
            remove_recursively(entry)?;
        }
        self.refresh(&physical)?;
        Ok(())
    }

    /// Where a new entry at `path` lies on disk: in the top layer holding its directory on disk, or the nearest of
    /// its ancestors.
    fn new_entry_path(&self, path: &VirtualPath) -> Result<PathBuf, Error> {
        let mut directory = path.parent();
        loop {
            let holding = self
                .layers
                .iter()
                .rev()
                .find(|layer| layer.physical_path(&directory).is_dir());
            if let Some(layer) = holding {
                return Ok(layer.physical_path(path));
            }
            if directory.is_root() {
                return Err(Error::NotFound { path: directory });
            }
            directory = directory.parent();
        }
    }

    /// Where the entry at `path` lies on disk in each layer holding it, from the bottom layer up.
    fn held_entry(&self, path: &VirtualPath) -> Result<Vec<PathBuf>, Error> {
        let physical = self.physical_paths(path);
        if path.is_root() || physical.is_empty() {
            return Err(Error::NotFound { path: path.clone() });
        }
        Ok(physical)
    }

    /// Where the entry at `from` lies on disk in each layer holding it, and where it goes at `to` in the same layer.
    fn layer_pairs(
        &self,
        from: &VirtualPath,
        to: &VirtualPath,
    ) -> Result<Vec<(PathBuf, PathBuf)>, Error> {
        self.held_entry(from)?;
        if to.is_within(from) {
            return Err(Error::IntoItself {
                from: from.clone(),
                to: to.clone(),
            });
        }
        Ok(self
            .layers
            .iter()
            .map(|layer| (layer.physical_path(from), layer.physical_path(to)))
            .filter(|(source, _)| is_on_disk(source))
            .collect())
    }

    /// Checks that no entry but `except` lies at `path`, nor one whose name differs only by case, which Windows
    /// cannot hold beside it.
    fn check_free(&self, path: &VirtualPath, except: Option<&VirtualPath>) -> Result<(), Error> {
        let taken = || Error::Exists { path: path.clone() };
        if path.is_root() {
            return Err(taken());
        }
        let parent = path.parent();
        let entries = match self.list(&parent) {
            Ok(entries) => entries,
            // Made with the entry.
            Err(Error::NotFound { .. }) => return Ok(()),
            Err(error) => return Err(error),
        };
        let name = path.file_name().to_lowercase();
        let is_taken = entries
            .filter(|entry| Some(entry.path) != except)
            .any(|entry| entry.path.file_name().to_lowercase() == name);
        if is_taken { Err(taken()) } else { Ok(()) }
    }
}

/// Whether an entry lies at `physical` on disk, a link included.
fn is_on_disk(physical: &Path) -> bool {
    fs::symlink_metadata(physical).is_ok()
}

/// The error of changing the entry at `path` on disk.
fn change(path: &Path, source: io::Error) -> Error {
    Error::Change {
        path: path.to_owned(),
        source,
    }
}

/// Copies the file or directory `source` to `target`, which must not exist, making its directory.
fn copy_recursively(source: &Path, target: &Path) -> Result<(), Error> {
    if let Some(directory) = target.parent() {
        fs::create_dir_all(directory).map_err(|error| change(directory, error))?;
    }
    if !source.is_dir() {
        return fs::copy(source, target)
            .map(drop)
            .map_err(|error| change(source, error));
    }
    fs::create_dir(target).map_err(|error| change(target, error))?;
    let entries = fs::read_dir(source).map_err(|error| change(source, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| change(source, error))?;
        copy_recursively(&entry.path(), &target.join(entry.file_name()))?;
    }
    Ok(())
}

/// Removes the file or directory `physical` from the disk, with what it holds.
fn remove_recursively(physical: &Path) -> Result<(), Error> {
    let removed = if physical.is_dir() {
        fs::remove_dir_all(physical)
    } else {
        fs::remove_file(physical)
    };
    removed.map_err(|error| change(physical, error))
}
