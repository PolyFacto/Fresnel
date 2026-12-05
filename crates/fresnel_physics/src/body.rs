//! The components of the physics: the shape and the height of an entity, its velocity, the
//! gravity that pulls it down, and the sensors.

use fresnel_ecs::{Component, Entity, SerialiseMode, SnapshotMode};
use fresnel_math::Vec2;
use serde::{Deserialize, Serialize};

use crate::Shape;

/// The shape of an entity on the ground plane, and its height, which the moving entities cannot
/// go through.
///
/// An entity with a collider and a [`Position`](fresnel_spatial::Position) is a body. Without a
/// [`Velocity`] or a [`Gravity`], it is static: the physics never moves it. With one, it moves,
/// and stops against the other bodies, static or moving, sliding along them.
///
/// The body rises `height` tiles from the height `z` of its position: two bodies whose heights
/// do not overlap do not collide, so that one walks on a bridge and another under it. A body of
/// infinite height, the default, covers every height, above and below its position, as a wall
/// does.
///
/// Snapshots capture it, and the formats of the ECS write it under the name `collider`, as
/// `(shape: Circle(radius: 0.3), height: 1.8)`. A scene may leave out the height, for a body that
/// covers every height.
///
/// ```
/// use fresnel_math::Vec2;
/// use fresnel_physics::{Collider, Shape};
///
/// let wall = Collider::new(Shape::rect(Vec2::new(4.0, 1.0)));
/// assert_eq!(wall.height, f32::INFINITY);
/// let character = Collider::new(Shape::circle(0.3)).with_height(1.8);
/// assert_eq!(character.height, 1.8);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collider {
    /// The shape of the entity, centred on its position.
    pub shape: Shape,
    /// How high the body rises from the height of its position, in tiles: infinite for a body
    /// that covers every height. A negative or NaN height counts as `0.0`.
    #[serde(default = "every_height")]
    pub height: f32,
}

impl Collider {
    /// A collider of shape `shape`, which covers every height.
    #[must_use]
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            height: every_height(),
        }
    }

    /// The collider, rising `height` tiles from the height of its position.
    #[must_use]
    pub fn with_height(self, height: f32) -> Self {
        Self { height, ..self }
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
/// sets it, for example from the actions of the player each tick. The height is moved by a
/// [`Gravity`].
///
/// Snapshots capture it, and the formats of the ECS write it under the name `velocity`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Velocity(pub Vec2);

impl Component for Velocity {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("velocity");
}

/// Gravity pulls the entity down, and the speed at which it rises or falls: the physics moves
/// the height `z` of its [`Position`](fresnel_spatial::Position) by it each tick.
///
/// Each tick, the speed loses the gravity of the [`PhysicsConfig`](crate::PhysicsConfig), then
/// the entity rises or falls by it. An entity with a [`Collider`] lands on the top of the body
/// under it, and stops under the body over it: its speed is then `0.0`. Standing on a body, it
/// is on the ground, and [`Gravity::jump`] launches it. One without a collider falls through
/// everything, and so does one whose collider covers every height: it needs a height to land.
///
/// Snapshots capture it, and the formats of the ECS write it under the name `gravity`. A scene
/// may give it as `"gravity": ()`, for an entity that does not move up or down yet.
///
/// ```
/// use fresnel_physics::Gravity;
///
/// let mut gravity = Gravity::default();
/// // Off the ground until a step of the physics lands it.
/// assert!(!gravity.jump(8.0));
/// assert_eq!(gravity.speed, 0.0);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gravity {
    /// The vertical speed of the entity, in tiles per second, positive up.
    pub speed: f32,
    /// Whether the entity stood on a body at the last step of the physics.
    on_ground: bool,
}

impl Gravity {
    /// Whether the entity stood on a body at the last step of the physics.
    #[must_use]
    pub fn on_ground(&self) -> bool {
        self.on_ground
    }

    /// Launches the entity up at `speed` tiles per second, if it is on the ground, and returns
    /// whether it did. It leaves the ground at once: a second jump before the next step of the
    /// physics does nothing.
    ///
    /// Jumping at `speed` raises the entity by about `speed² / (2 × gravity)` tiles.
    pub fn jump(&mut self, speed: f32) -> bool {
        if !self.on_ground {
            return false;
        }
        self.speed = speed;
        self.on_ground = false;
        true
    }

    /// Sets the speed and whether the entity is on the ground, after a step of the physics.
    pub(crate) fn set(&mut self, speed: f32, on_ground: bool) {
        self.speed = speed;
        self.on_ground = on_ground;
    }
}

impl Component for Gravity {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("gravity");
}

/// An area of the ground plane, centred on the position of its entity, that detects the bodies
/// entering and leaving it without stopping them: a trap, a door that opens, a zone that starts a
/// dialogue.
///
/// Each tick, the physics finds the entities with a [`Collider`] whose shape overlaps the area,
/// and whose height overlaps the height of the area, its own entity left out, after moving them.
/// The sensor has its own shape: an entity can be a body and a sensor at once, such as a
/// character that picks up what comes near it. As a collider, it covers every height by default.
///
/// Snapshots capture it, and the formats of the ECS write it under the name `sensor`. A scene
/// gives its shape and its height only, as in `"sensor": (shape: Circle(radius: 2.0))` or
/// `"sensor": (shape: Circle(radius: 2.0), height: 0.5)`: it starts with nothing inside.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sensor {
    /// The shape of the area, centred on the position of the entity.
    pub shape: Shape,
    /// How high the area rises from the height of its position, in tiles: infinite for an area
    /// that covers every height. A negative or NaN height counts as `0.0`.
    #[serde(default = "every_height")]
    pub height: f32,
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
    /// A sensor of shape `shape`, which covers every height, with nothing inside.
    #[must_use]
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            height: every_height(),
            inside: Vec::new(),
            entered: Vec::new(),
            left: Vec::new(),
        }
    }

    /// The sensor, rising `height` tiles from the height of its position.
    #[must_use]
    pub fn with_height(self, height: f32) -> Self {
        Self { height, ..self }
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

/// The height of a collider or a sensor that covers every height.
fn every_height() -> f32 {
    f32::INFINITY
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
