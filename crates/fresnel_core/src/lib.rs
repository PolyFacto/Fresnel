//! Foundation crate of the Fresnel engine.
//!
//! `fresnel_core` holds what every other engine crate builds on: math and base types, logging,
//! profiling zones and counters, and allocators. It depends on no other Fresnel crate, and stays free of
//! rendering, audio, input and windowing so that the simulation can run headless
//! (see `docs/architecture/overview.md`).

// `unsafe` is denied crate-wide; the only exception is the console FFI of `log::console`, which opts in
// explicitly with a documented `allow`.
#![deny(unsafe_code)]

mod error;
pub mod log;

pub use error::Error;
