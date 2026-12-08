//! Foundation crate of the Fresnel engine.
//!
//! `fresnel_core` holds what every other engine crate builds on: math and base types, logging,
//! profiling zones and counters, and allocators. It depends on no other Fresnel crate, and stays free of
//! rendering, audio, input and windowing so that the simulation can run headless
//! (see `docs/architecture/overview.md`).

#![forbid(unsafe_code)]
