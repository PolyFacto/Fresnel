//! Frames a demo captured, as the window showed them: what the commands measuring them share
//! (`light_reference.rs`, `steadiness.rs`).

use std::fs;
use std::path::Path;

use crate::error::Error;
use crate::image::{Image, LayerFormat};

/// Levels of 255 of an 8-bit sRGB value.
pub(crate) const LEVELS: f32 = 255.0;
/// Rec. 709's luma weights, applied to sRGB-encoded values: the brightness of a pixel as shown.
pub(crate) const LUMA_WEIGHTS: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// Channels of an RGBA pixel, and the index of its alpha.
pub(crate) const RGBA: usize = 4;
pub(crate) const ALPHA: usize = 3;

/// A captured frame, 8-bit RGBA.
///
/// # Errors
///
/// [`Error::ReadFrame`] if the file cannot be read, [`Error::InvalidFrame`] if it is not an 8-bit RGBA PNG image.
pub(crate) fn read_frame(path: &Path) -> Result<Image, Error> {
    let bytes = fs::read(path).map_err(|source| Error::ReadFrame {
        path: path.to_path_buf(),
        source,
    })?;
    Image::decode(&bytes, LayerFormat::rgba8()).map_err(|problem| Error::InvalidFrame {
        path: path.to_path_buf(),
        problem,
    })
}
