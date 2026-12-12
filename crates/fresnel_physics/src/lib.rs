//! Physics of the Fresnel engine (`docs/architecture/physics.md`).
//!
//! Its broadphase for crowds: a [`SpatialGrid`] buckets points of the ground plane by cell, so that the points
//! near a place are found by looking at a few cells instead of every point. It is rebuilt from scratch every
//! tick, in parallel on the job system, with a result that does not depend on the threads.
//!
//! Collisions (milestone M6, ADR 0056) start with the static world: an entity with a [`StaticCollider`] holds
//! its model's collision mesh, exported from Blender, at its position and turn. Scene files name it once
//! [`register_scene_components`] made it known to them. [`add_static_world`] bakes the pieces into one
//! [`StaticWorld`], whose queries find where a sphere touches it, where a moving sphere first hits it, and where
//! a ray meets it, the same on every machine.
//!
//! On it rolls the [`Ball`]: a rigid sphere that skids then rolls, slowed by its surface's friction and rolling
//! resistance, bounces with its restitution, and comes to rest, moved at each tick by [`add_balls`] with a
//! [`BallTuning`] read from the game's data files, and reporting its [`BallEvents`]. [`Trigger`] zones report the
//! balls entering and leaving them ([`TriggerEvents`]). Scripts see balls and zones, and handle their events
//! (ADR 0060).
//!
//! # Features
//!
//! - `profiling`: zones of the rebuild's passes (`physics.grid_stage`, `physics.grid_sort`), of the static
//!   world's bake (`physics.bake`) and of its queries (`physics.sphere_contacts`, `physics.sweep_sphere`,
//!   `physics.cast_ray`), through `fresnel_core`'s profiling.

#![forbid(unsafe_code)]

mod ball;
mod ball_system;
mod cell_lists;
mod cells;
mod scripting;
mod spatial_grid;
mod static_collider;
mod static_world;
mod static_world_system;
mod trigger;

pub use ball::{Ball, BallEvent, BallSettings, BallSettingsProblem, BallTuning};
pub use ball_system::{BallEvents, add_balls};
pub use spatial_grid::{GroundPoint, SpatialGrid};
pub use static_collider::{StaticCollider, register_scene_components};
pub use static_world::{
    BakeSummary, Contact, PlacedMesh, RayHit, StaticWorld, SurfaceId, SweepHit,
};
pub use static_world_system::{add_collision_meshes, add_static_world};
pub use trigger::{Crossing, SavedTrigger, Trigger, TriggerEvent, TriggerEvents};
