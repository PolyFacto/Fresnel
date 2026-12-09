//! What a type needs to be loaded from a file.

use std::error::Error;

/// A type that can be loaded from a file of the virtual file system: its loader.
///
/// Decoding runs in the background, on a worker of the job system: it may take milliseconds, but must not
/// touch the world or anything shared.
///
/// ```
/// use fresnel_assets::Asset;
///
/// /// A text file, as it is.
/// struct Text(String);
///
/// impl Asset for Text {
///     type Error = std::str::Utf8Error;
///
///     fn decode(bytes: &[u8]) -> Result<Self, Self::Error> {
///         Ok(Self(std::str::from_utf8(bytes)?.to_owned()))
///     }
/// }
/// ```
pub trait Asset: Sized + Send + Sync + 'static {
    /// Why the bytes of a file are not a valid asset of this type.
    type Error: Error + Send + 'static;

    /// The asset that `bytes`, the whole content of its file, describe.
    ///
    /// # Errors
    ///
    /// [`Self::Error`] if `bytes` are not a valid asset: the asset fails to load, and the error is logged with
    /// its path.
    fn decode(bytes: &[u8]) -> Result<Self, Self::Error>;
}
