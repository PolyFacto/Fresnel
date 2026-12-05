//! Math of the Fresnel engine: the world space types, on top of [`glam`], and the isometric
//! projection from world space to screen space.
//!
//! # World space
//!
//! The simulation runs in world space; isometric is only a projection, applied when drawing.
//!
//! - `x` and `y` lie on the ground plane, and `z` is the height above it.
//! - One unit is the side of one tile.
//! - Positions are [`WorldPos`], and displacements are plain [`Vec3`].
//!
//! # Screen space
//!
//! Screen positions are [`ScreenPos`], in pixels, with `x` to the right and `y` down. The origin
//! of the world projects to the origin of the screen: the camera is applied by the renderer.
//!
//! [`IsoProjection`] maps one space to the other: `+x` goes down and to the right on the screen,
//! `+y` down and to the left, and `+z` up.
//!
//! # Serialisation
//!
//! [`Vec2`], [`Vec3`], [`WorldPos`] and [`ScreenPos`] implement `Serialize` and `Deserialize` of
//! [`serde`](https://crates.io/crates/serde), so that the components and resources that hold
//! them can be written by the ECS. A vector is written as the tuple of its coordinates, and a
//! position as its vector: `WorldPos::new(1.0, 2.0, 3.0)` is `(1.0,2.0,3.0)` in the text format.
//!
//! # Examples
//!
//! ```
//! use fresnel_math::{IsoProjection, Vec2, WorldPos};
//!
//! let projection = IsoProjection::new(Vec2::new(32.0, 16.0), 16.0);
//! let tile = WorldPos::new(1.0, 0.0, 0.0);
//! let screen = projection.to_screen(tile);
//! assert_eq!(screen.0, Vec2::new(16.0, 8.0));
//! assert_eq!(projection.to_world(screen, 0.0), tile);
//! ```

mod iso;
mod world;

pub use glam;
pub use glam::{Vec2, Vec3};

pub use crate::iso::IsoProjection;
pub use crate::world::{ScreenPos, WorldPos};
