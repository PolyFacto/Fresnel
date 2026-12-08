//! Entity component system of the Fresnel engine, with archetype storage (ADR 0007).
//!
//! A [`World`] holds entities and their components:
//!
//! - an [`Entity`] is a generational handle: once its entity is despawned, every copy of the handle is detected as
//!   stale, even after its slot is reused by a new entity;
//! - a [`Component`] is any `Send + Sync + 'static` type that opts in with `impl Component for MyType {}`;
//! - entities are spawned with a [`Bundle`] (a tuple of components), then gain and lose components one at a time.
//!
//! Entities with the same set of components share an **archetype**, stored as a table: one contiguous column per
//! component, one row per entity. Iterating over a component reads its column in order, without gaps. Adding or
//! removing a component moves the entity's row to the table of the new set; the transitions between archetypes
//! are cached, so a move after the first one looks nothing up.
//!
//! The storage uses no `unsafe` code: a column is a `Vec<C>`, held behind a type-erased trait object and
//! downcast back to its type when accessed.
//!
//! # Features
//!
//! - `profiling`: counts entities spawned (`ecs.spawned`) and despawned (`ecs.despawned`), and entities moved
//!   between archetypes (`ecs.archetype_moves`), through `fresnel_core`'s profiling.
//!
//! Design notes: `docs/architecture/ecs.md`.

#![forbid(unsafe_code)]

mod archetype;
mod bundle;
mod column;
mod component;
mod entity;
mod error;
mod index;
mod table;
mod world;

pub use bundle::Bundle;
pub use component::Component;
pub use entity::Entity;
pub use error::Error;
pub use world::World;
