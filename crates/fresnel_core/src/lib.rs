//! Foundation crate of the Fresnel engine.
//!
//! `fresnel_core` holds what every other engine crate builds on: math ([`math`]) and base types, seeded random
//! numbers ([`Rng`]), logging, profiling zones and counters, and allocators (the
//! tests' [`allocation_count`]). It depends on no other Fresnel crate, and stays free of
//! rendering, audio, input and windowing so that the simulation can run headless
//! (see `docs/architecture/overview.md`).
//!
//! # Features
//!
//! - `profiling`: CPU timing zones and per-frame counters ([`profile_scope!`], [`profile_count!`],
//!   [`profile_set!`], and the `profile` module that collects them). Disabled by default: without it the
//!   macros expand to nothing and the `profile` module does not exist.

// `unsafe` is denied crate-wide. The exceptions opt in explicitly with a documented `allow`: the console FFI
// of `log::console`, the timestamp counter read of `profile::ticks`, and the counting allocator of the tests
// (`allocation_count`).
#![deny(unsafe_code)]

pub mod allocation_count;
mod clock;
mod error;
pub mod log;
pub mod math;
#[cfg(feature = "profiling")]
pub mod profile;
mod profile_macros;
mod random;
mod thread_label;

pub use error::Error;
pub use random::Rng;
