//! Integration tests of the assets crate, through its public API, on real directories.
//!
//! A single test binary with one module per topic, so that the shared helpers of `common` compile once.

mod common;
#[cfg(feature = "dev")]
mod content_edits;
#[cfg(feature = "dev")]
mod hot_reload;
mod loading;
mod pack_settings;
mod project_settings;
mod scenes;
mod virtual_file_system;
