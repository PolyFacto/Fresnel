//! The position of an entity in the simulation, and its interpolation between two ticks.

use fresnel_ecs::{Component, Query, Res, SerialiseMode, SnapshotMode, World};
use fresnel_math::WorldPos;
use fresnel_render::{Placement, Sprite};
use serde::{Deserialize, Serialize};

use crate::Time;

/// The position of an entity in the simulation, in world space, drawn smoothly between two
/// ticks.
///
/// The tick schedule moves `current`. Before each tick, the game loop keeps the position of the
/// previous tick, so that each frame draws the entity between the two: the [`Sprite`] of an
/// entity that has a `Position` is placed freely, at the position interpolated for the frame,
/// before the systems of the frame schedule run.
///
/// Snapshots capture it, and the formats of the ECS write it as its current position, under the
/// name `position`: the previous one is the current one after a read.
///
/// ```
/// use fresnel_engine::Position;
/// use fresnel_engine::math::{Vec3, WorldPos};
///
/// let mut position = Position::new(WorldPos::new(2.0, 3.0, 0.0));
/// position.current += Vec3::X;
/// assert_eq!(position.current, WorldPos::new(3.0, 3.0, 0.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "WorldPos", into = "WorldPos")]
pub struct Position {
    /// The position at the current tick, which the tick schedule moves.
    pub current: WorldPos,
    /// The position at the previous tick.
    previous: WorldPos,
}

impl Position {
    /// A position that has not moved since the previous tick.
    #[must_use]
    pub fn new(position: WorldPos) -> Self {
        Self {
            current: position,
            previous: position,
        }
    }

    /// The position at the previous tick.
    #[must_use]
    pub fn previous(&self) -> WorldPos {
        self.previous
    }

    /// Moves to `position` at once: the frames until the next tick draw the entity there,
    /// instead of on the way from where it was.
    pub fn teleport(&mut self, position: WorldPos) {
        *self = Self::new(position);
    }

    /// The position between the previous tick, for an `alpha` of `0.0`, and the current one, for
    /// an `alpha` of `1.0`. [`Time::alpha`] gives the one of the frame.
    #[must_use]
    pub fn interpolate(&self, alpha: f32) -> WorldPos {
        WorldPos(self.previous.0.lerp(self.current.0, alpha))
    }
}

impl Component for Position {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("position");
}

impl From<WorldPos> for Position {
    fn from(position: WorldPos) -> Self {
        Self::new(position)
    }
}

impl From<Position> for WorldPos {
    fn from(position: Position) -> Self {
        position.current
    }
}

/// Keeps the current position of every entity as its previous one, before a tick moves it.
pub(crate) fn keep_previous_positions(world: &mut World) {
    for position in world.query::<&mut Position>() {
        position.previous = position.current;
    }
}

/// Places the sprite of each entity that has a position where the frame draws it, between the
/// previous tick and the current one.
pub(crate) fn interpolate_sprites(mut sprites: Query<(&Position, &mut Sprite)>, time: Res<Time>) {
    let alpha = time.alpha();
    for (position, sprite) in &mut sprites {
        sprite.placement = Placement::Free(position.interpolate(alpha));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolate_goes_from_the_previous_tick_to_the_current_one() {
        let mut position = Position::new(WorldPos::new(1.0, 1.0, 0.0));
        position.current = WorldPos::new(3.0, 1.0, 2.0);
        assert_eq!(position.interpolate(0.0), WorldPos::new(1.0, 1.0, 0.0));
        assert_eq!(position.interpolate(0.5), WorldPos::new(2.0, 1.0, 1.0));
        assert_eq!(position.interpolate(1.0), WorldPos::new(3.0, 1.0, 2.0));
    }

    #[test]
    fn teleport_skips_the_interpolation() {
        let mut position = Position::new(WorldPos::ZERO);
        position.teleport(WorldPos::new(5.0, 0.0, 0.0));
        assert_eq!(position.interpolate(0.0), WorldPos::new(5.0, 0.0, 0.0));
    }

    #[test]
    fn keep_previous_positions_copies_the_current_ones() {
        let mut world = World::new();
        let entity = world.spawn(Position::new(WorldPos::ZERO));
        world.get_mut::<Position>(entity).unwrap().current = WorldPos::new(1.0, 0.0, 0.0);
        keep_previous_positions(&mut world);
        let position = world.get::<Position>(entity).unwrap();
        assert_eq!(position.previous(), WorldPos::new(1.0, 0.0, 0.0));
    }

    #[test]
    fn the_formats_write_the_current_position_only() {
        let mut position = Position::new(WorldPos::ZERO);
        position.current = WorldPos::new(1.0, 2.0, 3.0);
        let text = ron::to_string(&position).unwrap();
        let read: Position = ron::from_str(&text).unwrap();
        assert_eq!(read, Position::new(WorldPos::new(1.0, 2.0, 3.0)));
    }
}
