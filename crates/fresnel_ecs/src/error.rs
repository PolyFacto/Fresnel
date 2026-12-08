//! Errors of the ECS.

use std::fmt;

use crate::entity::Entity;

/// What can go wrong when changing a [`World`](crate::World), or building and running a
/// [`Schedule`](crate::Schedule).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The entity is not alive in this world: it was despawned, or comes from another world.
    NotAlive {
        /// The stale handle.
        entity: Entity,
    },
    /// A system needs a resource the world does not hold.
    MissingResource {
        /// The system's name.
        system: &'static str,
        /// The resource's type name.
        resource: &'static str,
    },
    /// An ordering constraint links systems of different stages, which already run one after the other.
    OrderAcrossStages {
        /// The name of the system that was to run first.
        first: &'static str,
        /// The name of the system that was to run after it.
        then: &'static str,
    },
    /// An ordering constraint would make a system run before itself, directly or through other constraints.
    OrderCycle {
        /// The name of the system that was to run first.
        first: &'static str,
        /// The name of the system that was to run after it.
        then: &'static str,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAlive { entity } => write!(
                f,
                "entity {entity} is not alive: it was despawned, or comes from another world"
            ),
            Self::MissingResource { system, resource } => write!(
                f,
                "system {system} needs resource {resource}, which the world does not hold"
            ),
            Self::OrderAcrossStages { first, then } => write!(
                f,
                "cannot order {first} before {then}: they belong to different stages"
            ),
            Self::OrderCycle { first, then } => write!(
                f,
                "cannot order {first} before {then}: {then} already runs before {first}"
            ),
        }
    }
}

impl std::error::Error for Error {}
