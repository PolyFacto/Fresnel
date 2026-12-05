//! The components of the physics: the shape of an entity, its velocity, and the sensors.

use fresnel_ecs::{Component, Entity, SerialiseMode, SnapshotMode};
use fresnel_math::Vec2;
use serde::{Deserialize, Serialize};

use crate::Shape;

/// The shape of an entity on the ground plane, which the moving entities cannot go through.
///
/// An entity with a collider and a [`Position`](fresnel_spatial::Position) is a body. Without a
/// [`Velocity`], it is static: the physics never moves it. With one, it moves, and stops against
/// the other bodies, static or moving, sliding along them.
///
/// Snapshots capture it, and the formats of the ECS write it as its shape, under the name
/// `collider`.
///
/// ```
/// use fresnel_math::Vec2;
/// use fresnel_physics::{Collider, Shape};
///
/// let wall = Collider::new(Shape::rect(Vec2::new(4.0, 1.0)));
/// assert_eq!(wall.shape, Shape::rect(Vec2::new(4.0, 1.0)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Collider {
    /// The shape of the entity, centred on its position.
    pub shape: Shape,
}

impl Collider {
    /// A collider of shape `shape`.
    #[must_use]
    pub fn new(shape: Shape) -> Self {
        Self { shape }
    }
}

impl Component for Collider {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("collider");
}

/// The velocity of an entity on the ground plane, in tiles per second: the physics moves its
/// [`Position`](fresnel_spatial::Position) by it each tick.
///
/// An entity with a [`Collider`] stops against the other bodies and slides along them; one
/// without moves freely, through everything. The physics never changes the velocity: the game
/// sets it, for example from the actions of the player each tick.
///
/// Snapshots capture it, and the formats of the ECS write it under the name `velocity`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Velocity(pub Vec2);

impl Component for Velocity {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("velocity");
}

/// An area of the ground plane, centred on the position of its entity, that detects the bodies
/// entering and leaving it without stopping them: a trap, a door that opens, a zone that starts a
/// dialogue.
///
/// Each tick, the physics finds the entities with a [`Collider`] whose shape overlaps the area,
/// its own entity left out, after moving them. The sensor has its own shape: an entity can be a
/// body and a sensor at once, such as a character that picks up what comes near it.
///
/// Snapshots capture it, and the formats of the ECS write it under the name `sensor`. A scene
/// gives its shape only, as in `"sensor": (shape: Circle(radius: 2.0))`: it starts with nothing
/// inside.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sensor {
    /// The shape of the area, centred on the position of the entity.
    pub shape: Shape,
    /// The entities inside, sorted.
    #[serde(default)]
    inside: Vec<Entity>,
    /// The entities that entered at the last step, sorted.
    #[serde(default)]
    entered: Vec<Entity>,
    /// The entities that left at the last step, sorted.
    #[serde(default)]
    left: Vec<Entity>,
}

impl Sensor {
    /// A sensor of shape `shape`, with nothing inside.
    #[must_use]
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            inside: Vec::new(),
            entered: Vec::new(),
            left: Vec::new(),
        }
    }

    /// The entities inside the area at the last step of the physics, sorted.
    #[must_use]
    pub fn inside(&self) -> &[Entity] {
        &self.inside
    }

    /// The entities that entered the area at the last step of the physics, sorted.
    #[must_use]
    pub fn entered(&self) -> &[Entity] {
        &self.entered
    }

    /// The entities that left the area at the last step of the physics, sorted: those that moved
    /// out, lost their collider or were despawned.
    #[must_use]
    pub fn left(&self) -> &[Entity] {
        &self.left
    }

    /// Replaces the entities inside with `now`, sorted, and sets those that entered and left.
    /// `now` gets the memory of the entities that were inside, to reuse.
    pub(crate) fn replace_inside(&mut self, now: &mut Vec<Entity>) {
        // Reading a world gives its entities new handles, which may not keep their order.
        self.inside.sort_unstable();
        self.inside.dedup();
        self.entered.clear();
        self.left.clear();
        let (mut before, mut after) = (self.inside.iter().peekable(), now.iter().peekable());
        loop {
            match (before.peek(), after.peek()) {
                (Some(&&old), Some(&&new)) if old == new => {
                    before.next();
                    after.next();
                }
                (Some(&&old), Some(&&new)) if old < new => {
                    self.left.push(old);
                    before.next();
                }
                (_, Some(&&new)) => {
                    self.entered.push(new);
                    after.next();
                }
                (Some(&&old), None) => {
                    self.left.push(old);
                    before.next();
                }
                (None, None) => break,
            }
        }
        std::mem::swap(&mut self.inside, now);
    }
}

impl Component for Sensor {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("sensor");
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::World;

    use super::*;

    #[test]
    fn the_entities_inside_need_not_be_sorted_before_a_step() {
        let mut world = World::new();
        let [a, b, c] = [(), (), ()].map(|()| world.spawn(()));
        let mut sensor = Sensor::new(Shape::circle(1.0));
        sensor.inside = vec![c, a];
        let mut now = vec![a, b, c];
        sensor.replace_inside(&mut now);
        assert_eq!(sensor.entered(), [b]);
        assert_eq!(sensor.left(), []);
        assert_eq!(sensor.inside(), [a, b, c]);
    }
}
