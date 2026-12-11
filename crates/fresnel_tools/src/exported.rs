//! The files a render leaves next to the rendered sprite besides its frames: what the render script exports for
//! the tool (read once, then removed), and the meshes the tool writes from it (a collision, a shadow), which `pack`
//! carries into the content.

use std::fs;
use std::io;
use std::path::Path;

use crate::error::Error;

/// The bytes of the file at `path`; `None` if there is none.
///
/// # Errors
///
/// The I/O error if it exists but cannot be read.
pub(crate) fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The text of the file at `path`, which is then removed; `None` if there is none.
///
/// # Errors
///
/// `unreadable`'s error if it exists but cannot be read as text, [`Error::WriteOutput`] if it cannot be removed.
pub(crate) fn take(
    path: &Path,
    unreadable: impl FnOnce(io::Error) -> Error,
) -> Result<Option<String>, Error> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(error)),
    };
    remove(path)?;
    Ok(Some(text))
}

/// Removes the file at `path`, if there is one.
///
/// # Errors
///
/// [`Error::WriteOutput`] if it exists but cannot be removed.
pub(crate) fn remove(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(Error::WriteOutput {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Writes `bytes` into the file at `path`.
///
/// # Errors
///
/// [`Error::WriteOutput`] if it cannot be written.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    fs::write(path, bytes).map_err(|source| Error::WriteOutput {
        path: path.to_owned(),
        source,
    })
}
