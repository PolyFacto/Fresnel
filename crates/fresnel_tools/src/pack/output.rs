//! The packed sprite's directory: files written only when their bytes change, and files of a former pack removed.

use std::fs;
use std::io;
use std::path::Path;

use fresnel_assets::SpriteLayer;

use crate::error::Error;

/// The directory a sprite is packed into, and what was done to it.
pub(super) struct Output<'a> {
    directory: &'a Path,
    /// Files written, whose bytes were new.
    pub(super) written: usize,
    /// Files left as they were, since they already held the same bytes.
    pub(super) unchanged: usize,
}

impl<'a> Output<'a> {
    /// The output directory `directory`, which must exist.
    pub(super) fn new(directory: &'a Path) -> Self {
        Self {
            directory,
            written: 0,
            unchanged: 0,
        }
    }

    /// Writes `bytes` into the file `name`, unless it already holds them: a file left untouched is not reloaded
    /// by a running game, nor seen as changed by anything watching it.
    ///
    /// # Errors
    ///
    /// [`Error::WriteOutput`] if the file cannot be written.
    pub(super) fn write(&mut self, name: &str, bytes: &[u8]) -> Result<(), Error> {
        let path = self.directory.join(name);
        if fs::read(&path).is_ok_and(|existing| existing == bytes) {
            self.unchanged += 1;
            return Ok(());
        }
        fs::write(&path, bytes).map_err(|source| Error::WriteOutput { path, source })?;
        self.written += 1;
        Ok(())
    }

    /// Removes the file `name` a former pack left, if there is one; returns whether there was.
    ///
    /// # Errors
    ///
    /// [`Error::WriteOutput`] if it cannot be removed.
    pub(super) fn remove(&self, name: &str) -> Result<bool, Error> {
        let path = self.directory.join(name);
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(source) => Err(Error::WriteOutput { path, source }),
        }
    }

    /// Removes the page files a former pack of more than `pages` pages left, so that no file the description
    /// does not name is shipped with the game. Returns how many were removed.
    ///
    /// # Errors
    ///
    /// [`Error::WriteOutput`] if one cannot be removed.
    pub(super) fn remove_former_pages(&self, pages: u32) -> Result<usize, Error> {
        let mut removed = 0;
        for page in pages.. {
            let mut has_page = false;
            for layer in SpriteLayer::ALL {
                if self.remove(&layer.page_file(page))? {
                    has_page = true;
                    removed += 1;
                }
            }
            if !has_page {
                break;
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TemporaryDirectory;

    #[test]
    fn a_file_is_written_only_when_its_bytes_change() {
        let directory = TemporaryDirectory::new("output_write");
        let mut output = Output::new(directory.path());
        output
            .write("a.txt", b"one")
            .expect("a new file is written");
        output
            .write("a.txt", b"one")
            .expect("an unchanged file is left");
        output
            .write("a.txt", b"two")
            .expect("a changed file is written");
        assert_eq!((output.written, output.unchanged), (2, 1));
        assert_eq!(
            fs::read(directory.path().join("a.txt")).expect("the file exists"),
            b"two"
        );
    }

    #[test]
    fn pages_beyond_the_new_ones_are_removed() {
        let directory = TemporaryDirectory::new("output_former_pages");
        for page in 0..3 {
            for layer in SpriteLayer::ALL {
                directory.write(Path::new(&layer.page_file(page)), &[]);
            }
        }
        directory.write(Path::new("notes.txt"), &[]);
        let output = Output::new(directory.path());
        assert_eq!(
            output.remove_former_pages(1).expect("pages can be removed"),
            2 * SpriteLayer::ALL.len()
        );
        assert!(
            directory
                .path()
                .join(SpriteLayer::Albedo.page_file(0))
                .is_file()
        );
        assert!(
            !directory
                .path()
                .join(SpriteLayer::Albedo.page_file(1))
                .exists()
        );
        assert!(directory.path().join("notes.txt").is_file());
    }
}
