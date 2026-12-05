//! Physics of the Fresnel engine: collisions on the ground plane, between static and moving
//! entities, heights, gravity and jumps, and sensors.
//!
//! An entity with a [`Collider`] and a [`Position`](fresnel_spatial::Position) is a body, of
//! a [`Shape`] on the ground plane, rising from the height of its position. A body without a
//! [`Velocity`] or a [`Gravity`] is static; the physics moves one with a velocity each tick, and
//! stops it against the other bodies whose heights overlap its own, static or moving, sliding
//! along them. A [`Gravity`] pulls a body down until it lands on the body under it, and lets it
//! jump. A [`Sensor`] finds the bodies that enter and leave an area, without stopping them.
//!
//! The engine runs [`move_bodies`], then [`update_sensors`], at the end of the tick schedule,
//! after the systems of the game. They keep their state in the [`Physics`] resource, and find
//! what can collide through an index of `fresnel_spatial`. A tick replayed on the same machine
//! gives the same result, as the networking needs.
//!
//! How to use the physics from engine and game code is described in
//! `docs/engine/procedures/physics.md`.

mod body;
mod shape;
mod step;

pub use crate::body::{Collider, Gravity, Sensor, Velocity};
pub use crate::shape::Shape;
pub use crate::step::{
    DEFAULT_GRAVITY_TILES_PER_S2, Physics, PhysicsConfig, move_bodies, update_sensors,
};
