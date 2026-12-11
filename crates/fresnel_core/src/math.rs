//! Math: vectors, matrices, quaternions, and the engine's geometric types.
//!
//! The vector, matrix and quaternion types are `glam`'s, re-exported (ADR 0022): engine crates, games and
//! scripts name them through this module, never through `glam`, so that the version is pinned in one place.
//! Their bytes can be uploaded to the GPU as they are (`bytemuck`'s `Pod`).
//!
//! [`deterministic`] holds the transcendental functions (`sin`, `exp`, `pow`…) simulation code and scripts call:
//! the standard library's differ between platforms in their last bit.
//!
//! World conventions (`docs/process/coding-conventions.md`): 1 unit = 1 meter, angles in radians, right-handed
//! coordinates with **Z up** and X, Y on the ground.

pub mod deterministic;
mod ray;

pub use glam::*;
pub use ray::Ray;
