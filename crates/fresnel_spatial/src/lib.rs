//! Spatial partition of the Fresnel engine: the [`Position`] of the entities, and the
//! [`SpatialIndex`] that finds which of them are near a point or inside an area of the ground
//! plane, without going through every entity.
//!
//! Physics, rendering and networking share the index. The engine inserts it in the world and
//! rebuilds it with [`index_positions`] at the start of each tick and of each frame.
//!
//! How to use the index from engine and game code is described in
//! `docs/engine/procedures/spatial.md`.

mod index;
mod position;

pub use crate::index::{
    DEFAULT_CELL_SIZE, GroundRect, SpatialConfig, SpatialIndex, index_positions,
};
pub use crate::position::{Position, keep_previous_positions};
