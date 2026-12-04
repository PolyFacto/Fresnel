//! Entity Component System of the Fresnel engine: the entities of a game, their components
//! stored as Structure of Arrays, its resources, and the queries that iterate over them.
//!
//! A [`World`] holds the whole state of a game:
//!
//! - an [`Entity`] names a thing of the world, and holds at most one value of each
//!   [`Component`] type;
//! - the entities that have the same set of components share an archetype, which stores each
//!   component in its own contiguous array, so that a [`Query`] visits them in linear passes;
//! - a [`Resource`] is data the world holds once, outside of any entity.
//!
//! How to use the ECS from engine and game code is described in
//! `docs/engine/procedures/ecs.md`.
//!
//! # Examples
//!
//! ```
//! use fresnel_ecs::{Component, World};
//!
//! struct Position(f32);
//! impl Component for Position {}
//!
//! struct Velocity(f32);
//! impl Component for Velocity {}
//!
//! let mut world = World::new();
//! let ball = world.spawn((Position(0.0), Velocity(2.0)));
//! let wall = world.spawn(Position(10.0));
//!
//! for (position, velocity) in world.query::<(&mut Position, &Velocity)>() {
//!     position.0 += velocity.0;
//! }
//!
//! assert_eq!(world.get::<Position>(ball).map(|position| position.0), Some(2.0));
//! assert_eq!(world.get::<Position>(wall).map(|position| position.0), Some(10.0));
//! ```

mod archetype;
mod bundle;
mod column;
mod component;
mod entity;
mod query;
mod resource;
mod world;

pub use crate::bundle::Bundle;
pub use crate::component::Component;
pub use crate::entity::Entity;
pub use crate::query::{Query, QueryIter};
pub use crate::resource::Resource;
pub use crate::world::World;
