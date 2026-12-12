//! A file found in the virtual file system, to be read later, on any thread.

use std::fs;
use std::path::{Path, PathBuf};

use fresnel_core::{profile_count, profile_scope};

use crate::{Error, VirtualPath};

/// A file of a [`VirtualFileSystem`](crate::VirtualFileSystem), found in the layer that provides it by
/// [`open`](crate::VirtualFileSystem::open).
///
/// It no longer needs the virtual file system: it can be sent to another thread and read there, which is how
/// assets are read in the background.
#[derive(Debug, Clone)]
pub struct VirtualFile {
    path: VirtualPath,
    /// Name of the layer that provides the file.
    layer: String,
    /// Where the file lies on disk in that layer.
    physical: PathBuf,
}

impl VirtualFile {
    pub(crate) fn new(path: VirtualPath, layer: String, physical: PathBuf) -> Self {
        Self {
            path,
            layer,
            physical,
        }
    }

    /// The file's virtual path.
    #[must_use]
    pub fn path(&self) -> &VirtualPath {
        &self.path
    }

    /// Where the file lies on disk, in the layer that provides it: where a tool writing the file back (an editor
    /// saving a scene) writes.
    #[must_use]
    pub fn physical_path(&self) -> &Path {
        &self.physical
    }

    /// The file's bytes, read from its layer.
    ///
    /// # Errors
    ///
    /// [`Error::Read`] if the file cannot be read from its layer, for instance if it was deleted from the disk.
    pub fn read(&self) -> Result<Vec<u8>, Error> {
        profile_scope!("assets.vfs.read");
        let bytes = fs::read(&self.physical).map_err(|source| Error::Read {
            path: self.path.clone(),
            layer: self.layer.clone(),
            source,
        })?;
        profile_count!("assets.vfs.bytes_read", bytes.len() as u64);
        Ok(bytes)
    }
}
