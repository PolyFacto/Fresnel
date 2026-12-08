//! Entity component system of the Fresnel engine, with archetype storage (ADR 0007) and a parallel schedule of
//! systems (ADR 0018).
//!
//! A [`World`] holds entities, their components, and resources:
//!
//! - an [`Entity`] is a generational handle: once its entity is despawned, every copy of the handle is detected as
//!   stale, even after its slot is reused by a new entity;
//! - a [`Component`] is any `Send + Sync + 'static` type that opts in with `impl Component for MyType {}`;
//! - entities are spawned with a [`Bundle`] (a tuple of components), then gain and lose components one at a time;
//! - a [`Resource`] is a value the world holds at most one of, outside any entity;
//! - a [`QueryState`] iterates over the entities that have a set of components, in sequence or in parallel on a
//!   `fresnel_jobs` job system.
//!
//! Game code runs as **systems**: functions whose parameters ([`Query`], [`Res`], [`ResMut`], [`Commands`],
//! `&JobSystem`) say what they read and write. A [`Schedule`] runs them in stages, in parallel wherever no system
//! writes what another uses, in an order that never depends on the threads.
//!
//! Entities with the same set of components share an **archetype**, stored as a table: one contiguous column per
//! component, one row per entity. A query reads the columns it needs in order, without gaps. Adding or
//! removing a component moves the entity's row to the table of the new set; the transitions between archetypes
//! are cached, so a move after the first one looks nothing up.
//!
//! A column is a `Vec<C>`, held behind a type-erased trait object and downcast back to its type when accessed. A
//! query downcasts each column it needs once per archetype, then reads plain slices. The only `unsafe` code
//! hands out a column (or a resource) mutably through a shared world, under a contract that queries and the
//! schedule uphold (module `cell`).
//!
//! # Features
//!
//! - `profiling`: counts entities spawned (`ecs.spawned`) and despawned (`ecs.despawned`), and entities moved
//!   between archetypes (`ecs.archetype_moves`), through `fresnel_core`'s profiling; records a zone per stage,
//!   per system run, and per application of a stage's commands (`ecs.commands`).
//!
//! Design notes: `docs/architecture/ecs.md`.

mod access;
mod archetype;
mod bundle;
mod cell;
mod column;
mod command;
mod component;
mod entity;
mod error;
mod index;
mod query;
mod resource;
mod schedule;
mod system;
mod table;
mod world;

pub use bundle::Bundle;
pub use command::Commands;
pub use component::Component;
pub use entity::Entity;
pub use error::Error;
pub use query::{
    Query, QueryData, QueryFilter, QueryItem, QueryState, ReadOnlyQueryData, With, Without,
};
pub use resource::Resource;
pub use schedule::{Schedule, StageId, SystemId};
pub use system::{Res, ResMut, SystemFunction, SystemParam, SystemParamItem};
pub use world::World;
