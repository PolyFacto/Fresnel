//! The code of the ECS that needs `unsafe`: the systems that run at the same time share one world,
//! and each of them borrows from it the columns and the resources it writes.
//!
//! # Soundness
//!
//! The columns of the archetypes and the resources are stored in [`SyncCell`]s, which can be
//! borrowed mutably through a shared world. Only this module does so, in three places:
//!
//! - [`World::query`](crate::World::query) borrows the world exclusively: no other reference to
//!   its columns exists while the query lives;
//! - a [`Schedule`] runs its systems on a world it borrows exclusively. Each parallel system
//!   declares what it reads and writes through the types of its parameters, and a system whose
//!   parameters conflict with each other is refused when it is added. Two systems that conflict
//!   never run at the same time: the later one waits for the earlier one;
//! - the parameters of a system, [`Query`] and [`ResMut`], borrow what they write only for as long
//!   as the system runs, and a [`Query`] gives one iterator at a time.
//!
//! [`SyncCell::get`] is safe, so the safe accessors of the world, such as `World::get`,
//! `Archetype::column` or `Resources::get`, read the cells without `unsafe`. While a schedule
//! runs, the parameters of the systems therefore reach the world only through the cells of what
//! they declared, borrowed as their access allows: they never call these accessors, apart from the
//! column of the entities, which no system writes.

mod access;
mod cell;
mod param;
mod query;
mod schedule;
mod system;

pub(crate) use self::cell::SyncCell;
pub use self::param::{Jobs, Query, Res, ResMut};
pub(crate) use self::query::query_world;
pub use self::query::{QueryData, QueryIter};
pub use self::schedule::Schedule;
pub use self::system::IntoSystem;
