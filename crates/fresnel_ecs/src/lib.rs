//! Entity Component System of the Fresnel engine: the entities of a game, their components
//! stored as Structure of Arrays, its resources, the queries that iterate over them, the
//! schedules that run its systems one tick at a time, and the snapshots and the serialisation of
//! its state.
//!
//! A [`World`] holds the whole state of a game:
//!
//! - an [`Entity`] names a thing of the world, and holds at most one value of each
//!   [`Component`] type;
//! - the entities that have the same set of components share an archetype, which stores each
//!   component in its own contiguous array, so that a query (see [`QueryData`]) visits them in
//!   linear passes;
//! - a [`Resource`] is data the world holds once, outside of any entity.
//!
//! A [`Schedule`] runs systems on a world: functions whose parameters, such as [`Query`] and
//! [`Res`], declare what they read and write (see [`IntoSystem`]). The systems that do not
//! conflict run in parallel on `fresnel_jobs`. A game runs its tick schedule once per fixed tick,
//! [`TICK_RATE_HZ`] times per second, and its frame schedule once per frame.
//!
//! A [`Snapshot`] captures the state of a world, which the world can be restored to later: the
//! networking rolls the simulation back to a past tick to replay it. Each component and resource
//! type says whether snapshots capture it (see [`SnapshotMode`]).
//!
//! The state of a world is also written to and read from a compact binary format, for the network
//! and the saves, and a text format, for the scenes (see [`World::to_binary`] and
//! [`World::to_text`]). Each component and resource type says whether the formats hold it, and
//! under which name (see [`SerialiseMode`]); reading finds the types by name in a
//! [`TypeRegistry`].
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
#[expect(
    unsafe_code,
    reason = "systems running in parallel borrow disjoint columns and resources of one world"
)]
mod raw;
mod resource;
mod serialise;
mod snapshot;
mod tick;
mod world;

pub use crate::bundle::Bundle;
pub use crate::component::Component;
pub use crate::entity::Entity;
pub use crate::raw::{IntoSystem, Jobs, Query, QueryData, QueryIter, Res, ResMut, Schedule};
pub use crate::resource::Resource;
pub use crate::serialise::{SerialiseError, SerialiseMode, TypeRegistry};
pub use crate::snapshot::{Snapshot, SnapshotMode};
pub use crate::tick::{TICK_DURATION, TICK_RATE_HZ};
pub use crate::world::World;
