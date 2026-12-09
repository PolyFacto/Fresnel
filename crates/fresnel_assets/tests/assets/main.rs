//! Integration tests of the assets crate, through its public API, on real directories.
//!
//! A single test binary with one module per topic, so that the shared helpers of `common` compile once.

mod common;
mod loading;
mod virtual_file_system;
