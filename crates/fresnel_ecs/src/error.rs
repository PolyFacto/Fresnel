//! Errors of the ECS.

use std::fmt;

use crate::entity::Entity;

/// What can go wrong when changing a [`World`](crate::World).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The entity is not alive in this world: it was despawned, or comes from another world.
    NotAlive {
        /// The stale handle.
        entity: Entity,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAlive { entity } => write!(
                f,
                "entity {entity} is not alive: it was despawned, or comes from another world"
            ),
        }
    }
}

impl std::error::Error for Error {}
