//! A step of the physics, once per tick: the moving bodies move and slide along what they meet,
//! then the sensors find what is inside them.
//!
//! The bodies are copied out of the ECS into arrays, and found through a [`SpatialIndex`] of
//! their own, rebuilt from their positions at each step: the index of the engine holds the
//! positions of the start of the tick, before the systems of the game moved them. The moving
//! bodies move one after the other, in the order of their entities, so that a tick replayed on
//! the same machine gives the same result whatever the order the ECS stores them in.
//!
//! The index finds a body by its centre: a search covers the area a body may meet, grown by the
//! half size of the largest body and by the farthest a body moved since the index was built. As
//! in a loose grid, the few bodies larger than half a cell, such as long walls, are kept out of
//! the index and looked at by every search, and so are the bodies that moved farther than half a
//! cell during the step: one of them would otherwise grow every search to cover the world.

use fresnel_ecs::{Entity, Query, ResMut, Resource, TICK_DURATION};
use fresnel_math::{Vec2, WorldPos};
use fresnel_spatial::{GroundRect, Position, SpatialConfig, SpatialIndex};

use crate::shape::{Hit, Rounded};
use crate::{Collider, Sensor, Velocity};

/// The gap, in tiles, a moving body keeps from what it stops against, so that its next move does
/// not start inside it.
const SKIN: f32 = 1.0e-3;

/// The number of times a moving body slides along what it meets in one step. A body stopped in a
/// corner needs two; the rest of its motion is dropped after the last one.
const MAX_SLIDES: usize = 4;

/// The number of times a moving body that starts a step overlapping other bodies is pushed out of
/// the one it overlaps most.
const MAX_PUSHES: usize = 4;

/// The motion, in tiles, under which a moving body stops sliding.
const MIN_MOTION: f32 = 1.0e-6;

/// What an entity is to the physics during a step: a slot in each of its arrays, or `NONE`.
#[derive(Clone, Copy)]
struct Slots {
    /// Its slot among the bodies.
    body: usize,
    /// Its slot among the moving entities.
    mover: usize,
}

impl Slots {
    const NONE: usize = usize::MAX;
    const EMPTY: Self = Self {
        body: Self::NONE,
        mover: Self::NONE,
    };
}

/// An entity that has a [`Velocity`], during a step.
#[derive(Clone, Copy)]
struct Mover {
    entity: Entity,
    /// Its motion during the step, in tiles.
    motion: Vec2,
    /// Its slot among the bodies, or `Slots::NONE` when it has no collider.
    body: usize,
    /// Its point on the ground plane at the start of the step, if it has a position.
    start: Option<Vec2>,
    /// Its point on the ground plane at the end of the step.
    end: Vec2,
}

/// The state of the physics between its systems, [`move_bodies`] and [`update_sensors`]: the
/// bodies, the index that finds them, and the buffers of a step, kept so that the next step does
/// not allocate.
///
/// The engine inserts it in the world. It holds nothing the next step needs: snapshots leave it
/// out, and each step starts again from the components.
pub struct Physics {
    /// The index of the bodies that have a position, by their point at the start of the step.
    index: SpatialIndex,
    /// The entity of each body.
    entities: Vec<Entity>,
    /// The point of each body on the ground plane: at the start of the step, then where it
    /// moved.
    points: Vec<Vec2>,
    /// The shape of each body.
    shapes: Vec<Rounded>,
    /// The entities that have a velocity.
    movers: Vec<Mover>,
    /// The slots of each entity, by its index.
    slots: Vec<Slots>,
    /// Half the side of a cell of the index, in tiles: the largest half size of the bodies it
    /// holds, and the farthest they move during a step before they are looked at apart.
    limit: f32,
    /// The bodies larger than `limit`, which the index does not hold.
    large: Vec<usize>,
    /// The bodies of the index that moved farther than `limit` during the step.
    strays: Vec<usize>,
    /// The largest half size of the bodies of the index, along `x` and `y`.
    reach: Vec2,
    /// The farthest a body of the index moved during the step, along `x` and `y`, the strays
    /// left out.
    moved: Vec2,
    /// The bodies a moving body may meet, by entity, and their slot.
    candidates: Vec<(Entity, usize)>,
    /// The entities inside a sensor.
    inside: Vec<Entity>,
}

impl Physics {
    /// The physics, which finds the bodies with an index of cells of `config`, as the
    /// [`SpatialIndex`] of the engine does.
    ///
    /// # Panics
    ///
    /// Panics if the side of a cell is not a positive and finite number.
    #[must_use]
    pub fn new(config: SpatialConfig) -> Self {
        Self {
            index: SpatialIndex::new(config),
            limit: config.cell_size / 2.0,
            large: Vec::new(),
            strays: Vec::new(),
            entities: Vec::new(),
            points: Vec::new(),
            shapes: Vec::new(),
            movers: Vec::new(),
            slots: Vec::new(),
            reach: Vec2::ZERO,
            moved: Vec2::ZERO,
            candidates: Vec::new(),
            inside: Vec::new(),
        }
    }

    /// Forgets the entities of the previous step.
    fn clear(&mut self) {
        for entity in self
            .entities
            .iter()
            .chain(self.movers.iter().map(|m| &m.entity))
        {
            self.slots[slot_index(*entity)] = Slots::EMPTY;
        }
        self.entities.clear();
        self.points.clear();
        self.shapes.clear();
        self.movers.clear();
    }

    /// The slots of `entity`, made empty if it has none yet.
    fn slots_mut(&mut self, entity: Entity) -> &mut Slots {
        let index = slot_index(entity);
        if index >= self.slots.len() {
            self.slots.resize(index + 1, Slots::EMPTY);
        }
        &mut self.slots[index]
    }

    /// The slots of `entity`.
    fn slots_of(&self, entity: Entity) -> Slots {
        self.slots
            .get(slot_index(entity))
            .copied()
            .unwrap_or(Slots::EMPTY)
    }

    /// Adds a body. Its point is set by [`Physics::place`].
    fn add_body(&mut self, entity: Entity, collider: &Collider) {
        let slot = self.entities.len();
        self.slots_mut(entity).body = slot;
        self.entities.push(entity);
        self.points.push(Vec2::NAN);
        self.shapes.push(collider.shape.rounded());
    }

    /// Adds a moving entity. Its point is set by [`Physics::place`].
    fn add_mover(&mut self, entity: Entity, velocity: Velocity) {
        let motion = velocity.0 * TICK_DURATION.as_secs_f32();
        let slot = self.movers.len();
        self.slots_mut(entity).mover = slot;
        self.movers.push(Mover {
            entity,
            // A motion that is not finite, or so large that its length is not, would spread NaN
            // through the positions.
            motion: if motion.length().is_finite() {
                motion
            } else {
                Vec2::ZERO
            },
            body: Slots::NONE,
            start: None,
            end: Vec2::ZERO,
        });
    }

    /// Sets the point of `entity`, if it is a body or a moving entity.
    fn place(&mut self, entity: Entity, position: WorldPos) {
        let slots = self.slots_of(entity);
        let point = position.0.truncate();
        if slots.body != Slots::NONE {
            self.points[slots.body] = point;
        }
        if slots.mover != Slots::NONE {
            let mover = &mut self.movers[slots.mover];
            mover.start = Some(point);
            mover.body = slots.body;
        }
    }

    /// Where `entity` ends the step, if it moved.
    fn end_of(&self, entity: Entity) -> Option<Vec2> {
        let mover = self.slots_of(entity).mover;
        (mover != Slots::NONE).then(|| self.movers[mover].end)
    }

    /// Moves the moving entities, one after the other, in the order of their entities.
    fn move_all(&mut self) {
        let limit = self.limit;
        let small = |shape: &Rounded| shape.reach().max_element() <= limit;
        let placed = || {
            (self.entities.iter().zip(&self.points).zip(&self.shapes))
                .filter(|((_, point), _)| point.is_finite())
        };
        self.index.rebuild(
            placed()
                .filter(|(_, shape)| small(shape))
                .map(|((&entity, point), _)| (entity, WorldPos(point.extend(0.0)))),
        );
        self.reach = placed()
            .filter(|(_, shape)| small(shape))
            .fold(Vec2::ZERO, |reach, (_, shape)| reach.max(shape.reach()));
        self.large.clear();
        self.large.extend(
            (0..self.entities.len())
                .filter(|&body| self.points[body].is_finite() && !small(&self.shapes[body])),
        );
        self.strays.clear();
        for mover in &self.movers {
            if mover.start.is_none() {
                self.slots[slot_index(mover.entity)].mover = Slots::NONE;
            }
        }
        self.movers.retain(|mover| mover.start.is_some());
        self.movers.sort_unstable_by_key(|mover| mover.entity);
        // The slots of the movers changed with the sort.
        for (slot, mover) in self.movers.iter().enumerate() {
            self.slots[slot_index(mover.entity)].mover = slot;
        }
        self.moved = Vec2::ZERO;
        for slot in 0..self.movers.len() {
            let mover = self.movers[slot];
            let Some(start) = mover.start else { continue };
            let end = if mover.body == Slots::NONE {
                start + mover.motion
            } else {
                let end = self.move_body(mover.entity, mover.body, start, mover.motion);
                self.points[mover.body] = end;
                let distance = (end - start).abs();
                if distance.max_element() <= self.limit {
                    self.moved = self.moved.max(distance);
                } else if small(&self.shapes[mover.body]) {
                    self.strays.push(mover.body);
                }
                end
            };
            self.movers[slot].end = end;
        }
    }

    /// Moves the body of `entity`, in slot `body`, from `start` by `motion`: out of what it
    /// overlaps first, then until it meets something, sliding along it. Returns where it ends.
    fn move_body(&mut self, entity: Entity, body: usize, start: Vec2, motion: Vec2) -> Vec2 {
        let shape = self.shapes[body];
        let distance = motion.length();
        let mut point = start;
        self.find_candidates(entity, shape, point, distance);
        for _ in 0..MAX_PUSHES {
            let Some(push) = self.push_out(shape, point) else {
                break;
            };
            // A push may go farther than the motion: the search starts again from there.
            point += push;
            self.find_candidates(entity, shape, point, distance);
        }
        self.slide(shape, point, motion)
    }

    /// Fills the candidates with the bodies but `entity` that a body of shape `shape` may meet
    /// while it goes at most `distance` away from `point`, sorted by entity.
    fn find_candidates(&mut self, entity: Entity, shape: Rounded, point: Vec2, distance: f32) {
        // A body that slides turns, but never goes farther than its motion: the area is around
        // where it starts rather than along its motion. The index holds the points of the start
        // of the step: a body that moved since is at most `moved` away from its point there, or
        // is a stray.
        let margin = Vec2::splat(distance) + shape.reach() + self.reach + self.moved;
        let area = GroundRect::new(point - margin, point + margin);
        self.candidates.clear();
        for found in self.index.within(area) {
            self.candidates
                .push((found, self.slots[slot_index(found)].body));
        }
        // The large bodies and the strays are few, but each is far from most bodies: only those
        // whose bounds reach the area are kept.
        let reach = Vec2::splat(distance) + shape.reach();
        for &body in self.large.iter().chain(&self.strays) {
            let apart = (self.points[body] - point).abs();
            if apart.cmple(reach + self.shapes[body].reach()).all() {
                self.candidates.push((self.entities[body], body));
            }
        }
        self.candidates.retain(|&(found, _)| found != entity);
        // A stray may also be found by the index, at the point it left.
        self.candidates.sort_unstable_by_key(|&(found, _)| found);
        self.candidates.dedup_by_key(|&mut (found, _)| found);
    }

    /// The push that takes a body of shape `shape` at `point` out of the candidate it overlaps
    /// most, if it overlaps one.
    fn push_out(&self, shape: Rounded, point: Vec2) -> Option<Vec2> {
        let mut deepest: Option<(f32, Vec2)> = None;
        for &(_, other) in &self.candidates {
            let sum = shape.sum(self.shapes[other]);
            let (distance, normal) = sum.distance(point - self.points[other]);
            if distance < 0.0 && deepest.is_none_or(|(depth, _)| distance < depth) {
                deepest = Some((distance, normal));
            }
        }
        deepest.map(|(distance, normal)| normal * (SKIN - distance))
    }

    /// Moves a body of shape `shape` from `point` by `motion`, until it meets a candidate, then
    /// along it, and returns where it ends.
    fn slide(&self, shape: Rounded, mut point: Vec2, mut motion: Vec2) -> Vec2 {
        let mut previous_normal: Option<Vec2> = None;
        for _ in 0..MAX_SLIDES {
            let length = motion.length();
            if length < MIN_MOTION {
                break;
            }
            let Some(hit) = self.first_hit(shape, point, motion) else {
                return point + motion;
            };
            // What the skin keeps the body from doing is left to the slide, so that a body sliding
            // along a wall keeps its speed along it.
            let travel = motion * ((hit.time * length - SKIN).max(0.0) / length);
            point += travel;
            motion -= travel;
            motion -= hit.normal * motion.dot(hit.normal);
            // On the ground plane, a body pushed back into the surface it slid along by a second
            // one is stuck in the corner between them.
            if previous_normal.is_some_and(|normal| motion.dot(normal) < 0.0) {
                break;
            }
            previous_normal = Some(hit.normal);
        }
        point
    }

    /// The first candidate a body of shape `shape` meets going from `point` by `motion`: the one
    /// of the smallest entity on a tie.
    fn first_hit(&self, shape: Rounded, point: Vec2, motion: Vec2) -> Option<Hit> {
        let mut first: Option<Hit> = None;
        for &(_, other) in &self.candidates {
            let sum = shape.sum(self.shapes[other]);
            if let Some(hit) = sum.cast(point - self.points[other], motion)
                && first.is_none_or(|first| hit.time < first.time)
            {
                first = Some(hit);
            }
        }
        first
    }

    /// Fills `sensor` with the bodies but `entity` that overlap it at `point`, where they ended
    /// the step.
    fn sense(&mut self, entity: Entity, point: Vec2, sensor: &mut Sensor) {
        let shape = sensor.shape.rounded();
        self.find_candidates(entity, shape, point, 0.0);
        self.inside.clear();
        for &(found, body) in &self.candidates {
            if shape
                .sum(self.shapes[body])
                .distance(self.points[body] - point)
                .0
                < 0.0
            {
                self.inside.push(found);
            }
        }
        sensor.replace_inside(&mut self.inside);
    }
}

impl Resource for Physics {}

/// The slot of `entity` in the slots of the physics.
fn slot_index(entity: Entity) -> usize {
    usize::try_from(entity.index()).expect("an entity index fits in a usize")
}

/// Moves the entities that have a [`Velocity`] and a [`Position`] by their velocity, for one
/// tick: those that have a [`Collider`] stop against the other bodies and slide along them.
///
/// The engine runs it in the tick schedule, after the systems of the game, then
/// [`update_sensors`].
pub fn move_bodies(
    mut colliders: Query<(Entity, &Collider)>,
    mut velocities: Query<(Entity, &Velocity)>,
    mut positions: Query<(Entity, &mut Position)>,
    mut physics: ResMut<Physics>,
) {
    let physics = &mut *physics;
    physics.clear();
    for (entity, collider) in &mut colliders {
        physics.add_body(entity, collider);
    }
    for (entity, velocity) in &mut velocities {
        physics.add_mover(entity, *velocity);
    }
    for (entity, position) in &mut positions {
        physics.place(entity, position.current);
    }
    physics.move_all();
    for (entity, position) in &mut positions {
        if let Some(end) = physics.end_of(entity) {
            position.current.0.x = end.x;
            position.current.0.y = end.y;
        }
    }
}

/// Finds the bodies inside each [`Sensor`] that has a [`Position`], where [`move_bodies`] left
/// them, and those that entered and left it.
///
/// The engine runs it in the tick schedule, right after [`move_bodies`], which it needs.
pub fn update_sensors(
    mut sensors: Query<(Entity, &Position, &mut Sensor)>,
    mut physics: ResMut<Physics>,
) {
    for (entity, position, sensor) in &mut sensors {
        physics.sense(entity, position.current.0.truncate(), sensor);
    }
}
