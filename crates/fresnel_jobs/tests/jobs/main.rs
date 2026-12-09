//! Integration tests of the job system, through its public API.
//!
//! A single test binary with one module per topic, so that the shared helpers of `common` compile once.

mod common;
mod detached;
mod job_system;
mod join;
mod parallel_for;
mod parallel_sort;
#[cfg(feature = "profiling")]
mod profiling;
mod scope;
mod stress;
mod task_graph;
