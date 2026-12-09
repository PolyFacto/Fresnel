//! Assets of the Fresnel engine: game content, read through a **layered virtual file system**.
//!
//! Content is never read from the disk directly. A [`VirtualFileSystem`] mounts **layers**, directories on disk,
//! in order: the game's content is the base layer, and each later layer (a mod, ADR 0013) adds files or overrides
//! those of the layers below. Files are named by a [`VirtualPath`], spelled the same way on every platform.
//!
//! ```no_run
//! use fresnel_assets::{VirtualFileSystem, VirtualPath};
//!
//! # fn main() -> Result<(), fresnel_assets::Error> {
//! let mut content = VirtualFileSystem::new();
//! content.mount_directory("base", "content")?;
//! content.mount_directory("mod: better swords", "mods/better_swords")?;
//!
//! // Read from the mod if it holds the file, from the game's content otherwise.
//! let sword = content.read(&VirtualPath::new("items/sword.ron")?)?;
//! for entry in content.list(&VirtualPath::new("items")?)? {
//!     fresnel_core::info!("{}: {:?}", entry.path, entry.kind);
//! }
//! # let _ = sword;
//! # Ok(())
//! # }
//! ```
//!
//! A path must match a file's name exactly, case included, on every platform: content that works on Windows
//! works on Linux. Each layer is indexed when it is mounted, so existence tests and listings never touch the disk.
//!
//! # Features
//!
//! - `profiling`: mount and read zones, and the bytes read counter, through `fresnel_core`'s profiling.
//!
//! Design notes: `docs/architecture/assets.md`.

#![forbid(unsafe_code)]

mod error;
mod file_system;
mod index;
mod layer;
mod path;

pub use error::Error;
pub use file_system::{DirEntry, EntryKind, VirtualFileSystem};
pub use path::{PathRule, VirtualPath};
