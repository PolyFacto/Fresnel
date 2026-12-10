//! Physics of the Fresnel engine (`docs/architecture/physics.md`).
//!
//! For now, its broadphase: a [`SpatialGrid`] buckets points of the ground plane by cell, so that the points
//! near a place are found by looking at a few cells instead of every point. It is rebuilt from scratch every
//! tick, in parallel on the job system, with a result that does not depend on the threads.
//!
//! Collisions (milestone M6, ADR 0056) start with the pieces of the static world: an entity with a
//! [`StaticCollider`] holds its model's collision mesh, exported from Blender, at its position and turn. Scene
//! files name it once [`register_scene_components`] made it known to them.
//!
//! # Features
//!
//! - `profiling`: zones of the rebuild's passes (`physics.grid_stage`, `physics.grid_sort`), through
//!   `fresnel_core`'s profiling.

#![forbid(unsafe_code)]

mod spatial_grid;
mod static_collider;

pub use spatial_grid::{GroundPoint, SpatialGrid};
pub use static_collider::{StaticCollider, register_scene_components};
