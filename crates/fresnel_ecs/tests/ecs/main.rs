//! Integration tests of the ECS, through its public API.
//!
//! A single test binary with one module per topic, so that the shared helpers of `common` compile once.

mod commands;
mod common;
mod drops;
mod lifecycle;
mod model;
mod moves;
#[cfg(feature = "profiling")]
mod profiling;
mod query;
mod resources;
mod schedule;
mod stale_handles;
