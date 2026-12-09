//! Layers: directories on disk, and the scan that lists every entry of one when it is mounted.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs;
use std::path::{Path, PathBuf};

use crate::{EntryKind, Error, VirtualPath};

/// One layer of a [`VirtualFileSystem`](crate::VirtualFileSystem): a directory on disk, whose entries appear at the
/// root of the virtual file system.
#[derive(Debug)]
pub(crate) struct Layer {
    /// Name shown in messages: `base`, or a mod's name.
    name: String,
    /// The directory on disk.
    root: PathBuf,
}

/// An entry found by a [`Layer::scan`]: its virtual path, spelled exactly as on disk, and its kind.
pub(crate) type ScannedEntry = (VirtualPath, EntryKind);

impl Layer {
    pub(crate) fn new(name: String, root: PathBuf) -> Self {
        Self { name, root }
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Where the entry at `path` lies on disk in this layer.
    pub(crate) fn physical_path(&self, path: &VirtualPath) -> PathBuf {
        let mut physical = self.root.clone();
        physical.extend(path.names());
        physical
    }

    /// The virtual path of `physical`, an entry on disk inside the layer's directory, or `None` if it lies
    /// elsewhere, is the layer's directory itself, or has a name a virtual path cannot hold.
    #[cfg(feature = "dev")]
    pub(crate) fn virtual_path(&self, physical: &Path) -> Option<VirtualPath> {
        let relative = physical.strip_prefix(&self.root).ok()?;
        let mut path = VirtualPath::ROOT;
        for component in relative.components() {
            let std::path::Component::Normal(name) = component else {
                return None;
            };
            path = path.join(name.to_str()?).ok()?;
        }
        (!path.is_root()).then_some(path)
    }

    /// Lists every file and directory of the layer, sorted by path (a directory before its content).
    ///
    /// Entries content could not name the same way on every platform are skipped with a warning naming them:
    /// names breaking a [`PathRule`](crate::PathRule), names that are not valid Unicode, names differing from
    /// another of the same directory only by case, and anything that is neither a file nor a directory (links are
    /// not followed).
    ///
    /// # Errors
    ///
    /// [`Error::Mount`] if a directory of the layer cannot be read.
    pub(crate) fn scan(&self) -> Result<Vec<ScannedEntry>, Error> {
        let mut entries = Vec::new();
        let mut directories = vec![VirtualPath::ROOT];
        while let Some(directory) = directories.pop() {
            for (name, kind) in self.read_directory(&directory)? {
                match directory.join(&name) {
                    Ok(path) => {
                        if kind == EntryKind::Directory {
                            directories.push(path.clone());
                        }
                        entries.push((path, kind));
                    }
                    Err(error) => self.skip(&self.physical_path(&directory).join(&name), error),
                }
            }
        }
        entries.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
        Ok(entries)
    }

    /// The names and kinds of the entries of one directory, sorted by name, without those that cannot be read the
    /// same way on every platform.
    fn read_directory(&self, directory: &VirtualPath) -> Result<Vec<(String, EntryKind)>, Error> {
        let physical = self.physical_path(directory);
        let mount_error = |source| Error::Mount {
            layer: self.name.clone(),
            directory: physical.clone(),
            source,
        };
        let mut entries = Vec::new();
        for entry in fs::read_dir(&physical).map_err(mount_error)? {
            let entry = entry.map_err(mount_error)?;
            let file_type = entry.file_type().map_err(mount_error)?;
            let kind = if file_type.is_file() {
                EntryKind::File
            } else if file_type.is_dir() {
                EntryKind::Directory
            } else {
                self.skip(
                    &entry.path(),
                    "neither a file nor a directory (links are not followed)",
                );
                continue;
            };
            match entry.file_name().into_string() {
                Ok(name) => entries.push((name, kind)),
                Err(_) => self.skip(&entry.path(), "the name is not valid Unicode"),
            }
        }
        entries.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
        for name in remove_case_clashes(&mut entries) {
            self.skip(
                &physical.join(name),
                "another name in its directory differs from it only by case, which Windows cannot tell apart",
            );
        }
        Ok(entries)
    }

    /// Reports an entry on disk left out of the layer.
    fn skip(&self, physical: &Path, reason: impl Display) {
        fresnel_core::warn!(
            "layer `{}`: skipped `{}`: {reason}",
            self.name,
            physical.display()
        );
    }
}

/// Removes from one directory's entries those whose name differs from another's only by case, and returns their
/// names in their order.
///
/// Windows cannot hold such names side by side, so keeping either one would make the content differ between
/// platforms.
fn remove_case_clashes(entries: &mut Vec<(String, EntryKind)>) -> Vec<String> {
    let mut counts = BTreeMap::<String, usize>::new();
    for (name, _) in entries.iter() {
        *counts.entry(name.to_lowercase()).or_default() += 1;
    }
    let mut removed = Vec::new();
    entries.retain(|(name, _)| {
        let clashes = counts[&name.to_lowercase()] > 1;
        if clashes {
            removed.push(name.clone());
        }
        !clashes
    });
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(names: &[&str]) -> Vec<(String, EntryKind)> {
        names
            .iter()
            .map(|name| ((*name).to_owned(), EntryKind::File))
            .collect()
    }

    #[test]
    fn names_differing_only_by_case_are_all_removed() {
        let mut names = entries(&["Hero.png", "a.png", "hero.png", "HERO.PNG", "été", "ÉTÉ"]);
        let removed = remove_case_clashes(&mut names);
        assert_eq!(names, entries(&["a.png"]));
        assert_eq!(removed, ["Hero.png", "hero.png", "HERO.PNG", "été", "ÉTÉ"]);
    }

    #[test]
    fn distinct_names_are_all_kept() {
        let mut names = entries(&["hero.png", "hero.ron", "hero"]);
        assert!(remove_case_clashes(&mut names).is_empty());
        assert_eq!(names, entries(&["hero.png", "hero.ron", "hero"]));
    }

    #[cfg(feature = "dev")]
    #[test]
    fn virtual_path_of_an_entry_on_disk_follows_its_names() {
        let layer = Layer::new("base".to_owned(), PathBuf::from("content"));
        let inside = Path::new("content").join("sprites").join("hero.png");
        assert_eq!(
            layer.virtual_path(&inside),
            Some(VirtualPath::new("sprites/hero.png").unwrap())
        );
        assert_eq!(layer.virtual_path(Path::new("content")), None, "the root");
        assert_eq!(layer.virtual_path(&Path::new("mods").join("a.png")), None);
        assert_eq!(
            layer.virtual_path(&Path::new("content").join("what?.png")),
            None
        );
    }

    #[test]
    fn physical_path_follows_the_virtual_names() {
        let layer = Layer::new("base".to_owned(), PathBuf::from("content"));
        let path = VirtualPath::new("sprites/hero.png").unwrap();
        assert_eq!(
            layer.physical_path(&path),
            Path::new("content").join("sprites").join("hero.png")
        );
        assert_eq!(
            layer.physical_path(&VirtualPath::ROOT),
            Path::new("content")
        );
    }
}
