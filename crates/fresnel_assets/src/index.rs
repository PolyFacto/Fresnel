//! The index of a virtual file system: every path its layers hold, and the layer each file is read from.

use std::collections::BTreeMap;
#[cfg(feature = "dev")]
use std::collections::BTreeSet;
use std::ops::Bound;

#[cfg(feature = "dev")]
use crate::Error;
use crate::layer::{Layer, ScannedEntry};
use crate::{EntryKind, VirtualPath};

/// What the index knows of one path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entry {
    /// A file, read from the layer at this position in the mount order.
    File {
        /// Position of the layer in the mount order.
        layer: usize,
    },
    /// A directory: its content is the union of the directories of every layer.
    Directory,
}

impl Entry {
    pub(crate) fn kind(self) -> EntryKind {
        match self {
            Self::File { .. } => EntryKind::File,
            Self::Directory => EntryKind::Directory,
        }
    }
}

/// Every path of every mounted layer, merged: ordered, so listings come sorted by path.
#[derive(Debug, Default)]
pub(crate) struct Index {
    /// Every entry but the root, which is always a directory.
    entries: BTreeMap<VirtualPath, Entry>,
}

impl Index {
    /// The index of every entry of `layers`, each scanned again, merged in mount order.
    ///
    /// # Errors
    ///
    /// [`Error::Mount`] if a directory of a layer cannot be read.
    #[cfg(feature = "dev")]
    pub(crate) fn scan(layers: &[Layer]) -> Result<Self, Error> {
        let mut index = Self::default();
        for (position, layer) in layers.iter().enumerate() {
            index.merge(layers, position, layer.scan()?);
        }
        Ok(index)
    }

    /// The files whose entry differs in `newer`: added, removed, or read from another layer.
    #[cfg(feature = "dev")]
    pub(crate) fn changed_files(&self, newer: &Self) -> BTreeSet<VirtualPath> {
        let differs = |path: &VirtualPath, entry: &Entry, other: &Self| {
            matches!(entry, Entry::File { .. }) && other.entries.get(path) != Some(entry)
        };
        let added = newer
            .entries
            .iter()
            .filter(|(path, entry)| differs(path, entry, self));
        let removed = self
            .entries
            .iter()
            .filter(|(path, entry)| differs(path, entry, newer));
        added.chain(removed).map(|(path, _)| path.clone()).collect()
    }

    /// What lies at `path`, if anything.
    pub(crate) fn get(&self, path: &VirtualPath) -> Option<Entry> {
        if path.is_root() {
            Some(Entry::Directory)
        } else {
            self.entries.get(path).copied()
        }
    }

    /// The entries lying directly in `directory`, sorted by path.
    pub(crate) fn children<'a>(
        &'a self,
        directory: &VirtualPath,
    ) -> impl Iterator<Item = (&'a VirtualPath, Entry)> + use<'a> {
        let prefix = directory.descendant_prefix();
        self.descendants(prefix.clone())
            .filter(move |(path, _)| path.is_child_of_prefix(&prefix))
    }

    /// Adds the entries of the layer mounted last, at position `layer` in `layers`, over those already indexed.
    ///
    /// A file overrides the file of a lower layer at the same path, and directories merge. When a path is a file in
    /// one layer and a directory in another, the upper layer wins with a warning: a directory hides the lower file,
    /// a file hides the lower directory and everything in it.
    ///
    /// `entries` must be sorted by path, as [`Layer::scan`] returns them, so that each directory comes before its
    /// content.
    pub(crate) fn merge(&mut self, layers: &[Layer], layer: usize, entries: Vec<ScannedEntry>) {
        for (path, kind) in entries {
            let added = match kind {
                EntryKind::File => Entry::File { layer },
                EntryKind::Directory => Entry::Directory,
            };
            match self.entries.insert(path.clone(), added) {
                Some(Entry::File { layer: lower }) if kind == EntryKind::Directory => {
                    fresnel_core::warn!(
                        "layer `{}`: directory `{path}` hides the file of layer `{}`",
                        layers[layer].name(),
                        layers[lower].name()
                    );
                }
                Some(Entry::Directory) if kind == EntryKind::File => {
                    fresnel_core::warn!(
                        "layer `{}`: file `{path}` hides the directory of the layers below, and its content",
                        layers[layer].name()
                    );
                    self.remove_descendants(&path);
                }
                _ => {}
            }
        }
    }

    /// The entries below `prefix`, a [`VirtualPath::descendant_prefix`], at any depth, sorted by path.
    fn descendants(&self, prefix: String) -> impl Iterator<Item = (&VirtualPath, Entry)> {
        self.entries
            .range::<str, _>((Bound::Included(prefix.as_str()), Bound::Unbounded))
            .take_while(move |(path, _)| path.as_str().starts_with(&prefix))
            .map(|(path, entry)| (path, *entry))
    }

    fn remove_descendants(&mut self, directory: &VirtualPath) {
        let doomed: Vec<VirtualPath> = self
            .descendants(directory.descendant_prefix())
            .map(|(path, _)| path.clone())
            .collect();
        for path in doomed {
            self.entries.remove(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const FILE: EntryKind = EntryKind::File;
    const DIRECTORY: EntryKind = EntryKind::Directory;

    fn layers(count: usize) -> Vec<Layer> {
        (0..count)
            .map(|position| {
                Layer::new(
                    format!("layer {position}"),
                    PathBuf::from(position.to_string()),
                )
            })
            .collect()
    }

    fn path(text: &str) -> VirtualPath {
        VirtualPath::new(text).unwrap()
    }

    /// Builds an index by merging each layer's entries in order.
    fn index_of(layer_entries: &[&[(&str, EntryKind)]]) -> Index {
        let layers = layers(layer_entries.len());
        let mut index = Index::default();
        for (layer, entries) in layer_entries.iter().enumerate() {
            let mut scanned: Vec<ScannedEntry> = entries
                .iter()
                .map(|(text, kind)| (path(text), *kind))
                .collect();
            scanned.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
            index.merge(&layers, layer, scanned);
        }
        index
    }

    fn children_of(index: &Index, directory: &str) -> Vec<String> {
        index
            .children(&path(directory))
            .map(|(path, _)| path.to_string())
            .collect()
    }

    #[test]
    fn upper_layer_overrides_a_file() {
        let index = index_of(&[&[("hero.png", FILE)], &[("hero.png", FILE)]]);
        assert_eq!(index.get(&path("hero.png")), Some(Entry::File { layer: 1 }));
    }

    #[test]
    fn upper_directory_hides_a_lower_file() {
        let index = index_of(&[
            &[("hero", FILE)],
            &[("hero", DIRECTORY), ("hero/walk.png", FILE)],
        ]);
        assert_eq!(index.get(&path("hero")), Some(Entry::Directory));
        assert_eq!(
            index.get(&path("hero/walk.png")),
            Some(Entry::File { layer: 1 })
        );
    }

    #[test]
    fn upper_file_hides_a_lower_directory_and_its_content() {
        let base: &[(&str, EntryKind)] = &[
            ("hero", DIRECTORY),
            ("hero/walk", DIRECTORY),
            ("hero/walk/0.png", FILE),
            ("hero.png", FILE),
            ("heroes", DIRECTORY),
        ];
        let index = index_of(&[base, &[("hero", FILE)]]);
        assert_eq!(index.get(&path("hero")), Some(Entry::File { layer: 1 }));
        assert_eq!(index.get(&path("hero/walk")), None);
        assert_eq!(index.get(&path("hero/walk/0.png")), None);
        assert_eq!(children_of(&index, ""), ["hero", "hero.png", "heroes"]);
    }

    #[test]
    fn children_exclude_deeper_entries_and_neighbours() {
        let index = index_of(&[&[
            ("a", DIRECTORY),
            ("a/b", DIRECTORY),
            ("a/b/c.png", FILE),
            ("a/d.png", FILE),
            ("a.png", FILE),
            ("a-b", DIRECTORY),
            ("ab", FILE),
        ]]);
        assert_eq!(children_of(&index, "a"), ["a/b", "a/d.png"]);
        assert_eq!(children_of(&index, "a/b"), ["a/b/c.png"]);
        assert_eq!(children_of(&index, ""), ["a", "a-b", "a.png", "ab"]);
    }

    #[cfg(feature = "dev")]
    #[test]
    fn changed_files_are_those_added_removed_or_read_from_another_layer() {
        let older = index_of(&[
            &[("kept.png", FILE), ("removed.png", FILE), ("hero", FILE)],
            &[("moved.png", FILE)],
        ]);
        let newer = index_of(&[
            &[("kept.png", FILE), ("moved.png", FILE), ("added.png", FILE)],
            &[("hero", DIRECTORY)],
        ]);
        let changed: Vec<String> = older
            .changed_files(&newer)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(changed, ["added.png", "hero", "moved.png", "removed.png"]);
    }

    #[test]
    fn root_is_always_a_directory() {
        assert_eq!(
            Index::default().get(&VirtualPath::ROOT),
            Some(Entry::Directory)
        );
        assert_eq!(Index::default().children(&VirtualPath::ROOT).count(), 0);
    }
}
