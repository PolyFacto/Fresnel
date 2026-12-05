//! The kinds of assets: the [`Asset`] trait, the [`AssetLoader`] trait that reads them from the
//! bytes of a file, and the errors of a load.

use std::any::Any;
use std::error::Error;
use std::fmt;
use std::io;

/// A type of asset, loaded from files by an [`AssetLoader`].
///
/// It is a marker trait, implemented by hand:
///
/// ```
/// struct Dialogue {
///     lines: Vec<String>,
/// }
/// impl fresnel_assets::Asset for Dialogue {}
/// ```
pub trait Asset: Send + Sync + 'static {}

/// Reads an asset of type [`AssetLoader::Asset`] from the bytes of a file.
///
/// A loader is registered with [`Assets::register_loader`](crate::Assets::register_loader), for
/// the file extensions it gives. It runs on the job system, so it does not block on a lock or on
/// I/O: the bytes of the file are read before it is called.
///
/// # Examples
///
/// ```
/// use std::str::Utf8Error;
///
/// use fresnel_assets::{Asset, AssetLoader};
///
/// struct Dialogue {
///     lines: Vec<String>,
/// }
/// impl Asset for Dialogue {}
///
/// struct DialogueLoader;
///
/// impl AssetLoader for DialogueLoader {
///     type Asset = Dialogue;
///     type Error = Utf8Error;
///
///     fn extensions(&self) -> &[&str] {
///         &["dialogue"]
///     }
///
///     fn load(&self, bytes: &[u8]) -> Result<Dialogue, Utf8Error> {
///         let text = std::str::from_utf8(bytes)?;
///         Ok(Dialogue {
///             lines: text.lines().map(String::from).collect(),
///         })
///     }
/// }
/// ```
pub trait AssetLoader: Send + Sync + 'static {
    /// The type of asset this loader makes.
    type Asset: Asset;
    /// The error returned when the bytes are not a valid asset.
    type Error: Error + Send + Sync + 'static;

    /// The extensions of the files this loader reads, without the dot, such as `"png"`. They are
    /// matched without regard to case.
    fn extensions(&self) -> &[&str];

    /// Reads an asset from the bytes of a file.
    ///
    /// # Errors
    ///
    /// Returns an error when the bytes are not a valid asset.
    fn load(&self, bytes: &[u8]) -> Result<Self::Asset, Self::Error>;
}

/// A loaded asset, whose type is known only to the code that asked for it.
pub(crate) type AnyAsset = Box<dyn Any + Send + Sync>;

/// An [`AssetLoader`] whose type of asset is erased, so that loaders of every type share a table.
pub(crate) trait ErasedLoader: Send + Sync {
    fn load(&self, bytes: &[u8]) -> Result<AnyAsset, LoadError>;
}

impl<L: AssetLoader> ErasedLoader for L {
    fn load(&self, bytes: &[u8]) -> Result<AnyAsset, LoadError> {
        match AssetLoader::load(self, bytes) {
            Ok(asset) => Ok(Box::new(asset)),
            Err(error) => Err(LoadError::Decode(Box::new(error))),
        }
    }
}

/// Why an asset failed to load, given by [`Assets::error`](crate::Assets::error).
#[derive(Debug)]
#[non_exhaustive]
pub enum LoadError {
    /// No loader of the requested type of asset is registered for the extension of the file.
    NoLoader {
        /// The extension of the file, in lowercase and without the dot, or an empty string if it
        /// has none or if it is not valid Unicode.
        extension: String,
    },
    /// The file could not be read.
    Read(io::Error),
    /// The loader rejected the bytes of the file.
    Decode(Box<dyn Error + Send + Sync>),
    /// The loader panicked.
    Panicked,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoLoader { extension } => {
                write!(f, "no loader is registered for the extension `{extension}`")
            }
            Self::Read(error) => write!(f, "the file could not be read: {error}"),
            Self::Decode(error) => write!(f, "the file is not a valid asset: {error}"),
            Self::Panicked => f.write_str("the loader panicked"),
        }
    }
}

impl Error for LoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read(error) => Some(error),
            Self::Decode(error) => Some(error.as_ref()),
            Self::NoLoader { .. } | Self::Panicked => None,
        }
    }
}
