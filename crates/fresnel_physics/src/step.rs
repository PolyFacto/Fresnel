//! A step of the physics, once per tick: the moving bodies move and slide along what they meet,
//! then rise or fall, and the sensors find what is inside them.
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
//!
//! The index looks at the ground plane only: the bodies it finds are then kept or left out by
//! their heights. A moving body first moves on the ground plane among the bodies whose heights
//! overlap its own, then rises or falls among those under and over it.

use fresnel_ecs::{Entity, Query, ResMut, Resource, TICK_DURATION};
use fresnel_math::{Vec2, Vec3, WorldPos};
use fresnel_spatial::{GroundRect, Position, SpatialConfig, SpatialIndex};

use crate::shape::{HEIGHT_SKIN, Hit, Rounded, Span};
use crate::{Collider, Gravity, Sensor, Velocity};

/// The gravity of a [`PhysicsConfig`] by default, in tiles per second squared: about three times
/// that of the Earth for a tile of one metre, as games use for jumps that feel quick.
pub const DEFAULT_GRAVITY_TILES_PER_S2: f32 = 30.0;

/// The settings of the physics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsConfig {
    /// How fast the vertical speed of an entity with a [`Gravity`] falls, in tiles per second
    /// squared: [`DEFAULT_GRAVITY_TILES_PER_S2`] by default.
    pub gravity: f32,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            gravity: DEFAULT_GRAVITY_TILES_PER_S2,
        }
    }
}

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

/// An entity that has a [`Velocity`] or a [`Gravity`], during a step.
#[derive(Clone, Copy)]
struct Mover {
    entity: Entity,
    /// Its motion on the ground plane during the step, in tiles.
    motion: Vec2,
    /// Its vertical speed, in tiles per second, if it has a gravity: at the start of the step,
    /// then at its end.
    fall: Option<f32>,
    /// Whether it ends the step standing on a body.
    on_ground: bool,
    /// Its slot among the bodies, or `Slots::NONE` when it has no collider.
    body: usize,
    /// Its position at the start of the step, if it has one.
    start: Option<Vec3>,
    /// Its position at the end of the step.
    end: Vec3,
}

/// What a body covers during a step: its point on the ground plane, its shape and its heights,
/// at the start of the step, then where it moved, and its height as its collider gives it.
///
/// They are kept together, rather than in an array each, because each test of a body against
/// another reads the first three, and placing a body reads its height: 32 bytes, in one cache
/// line, instead of one line per array.
#[derive(Clone, Copy)]
struct Body {
    point: Vec2,
    shape: Rounded,
    span: Span,
    height: f32,
}

/// How a body that overlaps another gets out of it.
#[derive(Clone, Copy)]
enum Push {
    /// By this much on the ground plane.
    Plane(Vec2),
    /// By going up or down to this height.
    To(f32),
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
    /// Where each body is and what it covers, read together each time a body is tested.
    bodies: Vec<Body>,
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
    candidates: Vec<(Entity, Body)>,
    /// The entities inside a sensor.
    inside: Vec<Entity>,
    /// How much the vertical speed of a falling entity changes in a step, in tiles per second.
    gravity_step: f32,
}

impl Physics {
    /// The physics of `config`, which finds the bodies with an index of cells of `spatial`, as
    /// the [`SpatialIndex`] of the engine does.
    ///
    /// # Panics
    ///
    /// Panics if the side of a cell is not a positive and finite number, or if the gravity is not
    /// finite.
    #[must_use]
    pub fn new(spatial: SpatialConfig, config: PhysicsConfig) -> Self {
        assert!(
            config.gravity.is_finite(),
            "the gravity of the physics must be finite, not {}",
            config.gravity
        );
        Self {
            index: SpatialIndex::new(spatial),
            limit: spatial.cell_size / 2.0,
            large: Vec::new(),
            strays: Vec::new(),
            entities: Vec::new(),
            bodies: Vec::new(),
            movers: Vec::new(),
            slots: Vec::new(),
            reach: Vec2::ZERO,
            moved: Vec2::ZERO,
            candidates: Vec::new(),
            inside: Vec::new(),
            gravity_step: config.gravity * TICK_DURATION.as_secs_f32(),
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
        self.bodies.clear();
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
        self.bodies.push(Body {
            point: Vec2::NAN,
            shape: collider.shape.rounded(),
            span: Span::new(f32::NAN, collider.height),
            height: collider.height,
        });
    }

    /// The mover of `entity`, added standing still if it has none yet. Its point is set by
    /// [`Physics::place`].
    fn mover_mut(&mut self, entity: Entity) -> &mut Mover {
        let next = self.movers.len();
        let slots = self.slots_mut(entity);
        if slots.mover != Slots::NONE {
            let slot = slots.mover;
            return &mut self.movers[slot];
        }
        slots.mover = next;
        self.movers.push(Mover {
            entity,
            motion: Vec2::ZERO,
            fall: None,
            on_ground: false,
            body: Slots::NONE,
            start: None,
            end: Vec3::ZERO,
        });
        &mut self.movers[next]
    }

    /// Adds an entity that moves on the ground plane.
    fn add_velocity(&mut self, entity: Entity, velocity: Velocity) {
        let motion = velocity.0 * TICK_DURATION.as_secs_f32();
        // A motion that is not finite, or so large that its length is not, would spread NaN
        // through the positions.
        self.mover_mut(entity).motion = if motion.length().is_finite() {
            motion
        } else {
            Vec2::ZERO
        };
    }

    /// Adds an entity that gravity pulls down, at vertical speed `speed`.
    fn add_gravity(&mut self, entity: Entity, speed: f32) {
        // A speed that is not finite would spread NaN through the positions.
        self.mover_mut(entity).fall = Some(if speed.is_finite() { speed } else { 0.0 });
    }

    /// Sets the position of `entity`, if it is a body or a moving entity.
    fn place(&mut self, entity: Entity, position: WorldPos) {
        let slots = self.slots_of(entity);
        if slots.body != Slots::NONE {
            let body = &mut self.bodies[slots.body];
            body.point = position.0.truncate();
            body.span = Span::new(position.0.z, body.height);
        }
        if slots.mover != Slots::NONE {
            let mover = &mut self.movers[slots.mover];
            mover.start = Some(position.0);
            mover.body = slots.body;
        }
    }

    /// Where `entity` ends the step, if it moved.
    fn end_of(&self, entity: Entity) -> Option<Vec3> {
        let mover = self.slots_of(entity).mover;
        (mover != Slots::NONE).then(|| self.movers[mover].end)
    }

    /// The vertical speed of `entity` at the end of the step, and whether it stands on a body, if
    /// it fell.
    fn fall_of(&self, entity: Entity) -> Option<(f32, bool)> {
        let mover = self.slots_of(entity).mover;
        if mover == Slots::NONE {
            return None;
        }
        let mover = &self.movers[mover];
        mover.fall.map(|speed| (speed, mover.on_ground))
    }

    /// Moves the moving entities, one after the other, in the order of their entities.
    fn move_all(&mut self) {
        let limit = self.limit;
        let small = |shape: &Rounded| shape.reach().max_element() <= limit;
        let placed =
            || (self.entities.iter().zip(&self.bodies)).filter(|(_, body)| body.point.is_finite());
        self.index.rebuild(
            placed()
                .filter(|(_, body)| small(&body.shape))
                .map(|(&entity, body)| (entity, WorldPos(body.point.extend(0.0)))),
        );
        self.reach = placed()
            .filter(|(_, body)| small(&body.shape))
            .fold(Vec2::ZERO, |reach, (_, body)| reach.max(body.shape.reach()));
        self.large.clear();
        self.large.extend((0..self.entities.len()).filter(|&slot| {
            let body = &self.bodies[slot];
            body.point.is_finite() && !small(&body.shape)
        }));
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
            let mut mover = self.movers[slot];
            let Some(start) = mover.start else { continue };
            if mover.body == Slots::NONE {
                let (z, speed) = match mover.fall {
                    Some(speed) => {
                        let speed = speed - self.gravity_step;
                        (start.z + speed * TICK_DURATION.as_secs_f32(), Some(speed))
                    }
                    None => (start.z, None),
                };
                mover.end = (start.truncate() + mover.motion).extend(z);
                mover.fall = speed;
            } else {
                self.move_body(&mut mover);
                let distance = (mover.end.truncate() - start.truncate()).abs();
                if distance.max_element() <= self.limit {
                    self.moved = self.moved.max(distance);
                } else if small(&self.bodies[mover.body].shape) {
                    self.strays.push(mover.body);
                }
            }
            self.movers[slot] = mover;
        }
    }

    /// Moves the body of `mover` from where it starts: out of what it overlaps first, then by its
    /// motion until it meets something, sliding along it, then up or down by its vertical speed.
    /// Sets where it ends, and its vertical speed.
    fn move_body(&mut self, mover: &mut Mover) {
        let Some(start) = mover.start else { return };
        let (entity, body) = (mover.entity, mover.body);
        let Body { shape, height, .. } = self.bodies[body];
        let distance = mover.motion.length();
        let mut point = start.truncate();
        let mut z = start.z;
        self.find_candidates(entity, shape, point, distance);
        for _ in 0..MAX_PUSHES {
            match self.push_out(shape, point, z, height) {
                None => break,
                Some(Push::Plane(push)) => {
                    // A push may go farther than the motion: the search starts again from there.
                    point += push;
                    self.find_candidates(entity, shape, point, distance);
                }
                Some(Push::To(to)) => z = to,
            }
        }
        point = self.slide(shape, Span::new(z, height), point, mover.motion);
        // The candidates cover every body the shape may overlap where it ends, at any height.
        if let Some(speed) = mover.fall {
            let (to, speed, on_ground) = self.fall(shape, point, z, height, speed);
            z = to;
            mover.fall = Some(speed);
            mover.on_ground = on_ground;
        }
        self.bodies[body].point = point;
        self.bodies[body].span = Span::new(z, height);
        mover.end = point.extend(z);
    }

    /// Moves a body of shape `shape` at `point`, rising `height` from `z`, up or down by its
    /// vertical speed `speed` after the gravity of a step, until it lands on a candidate or meets
    /// one over it. Returns the height `z` where it ends, its vertical speed and whether it
    /// stands on a candidate.
    fn fall(
        &self,
        shape: Rounded,
        point: Vec2,
        z: f32,
        height: f32,
        speed: f32,
    ) -> (f32, f32, bool) {
        let speed = speed - self.gravity_step;
        let rise = speed * TICK_DURATION.as_secs_f32();
        let span = Span::new(z, height);
        let under = self
            .candidates
            .iter()
            .map(|(_, other)| other)
            .filter(|other| shape.sum(other.shape).distance(point - other.point).0 < 0.0);
        if rise <= 0.0 {
            // The highest top between the bottom of the body and where it falls to: a body
            // standing on it falls by nothing and lands on it again, which keeps it on the ground.
            // A top that the skin keeps from overlapping the body is landed on too.
            let floor = under
                .map(|other| other.span.top)
                .filter(|&top| top <= span.bottom + HEIGHT_SKIN && top >= span.bottom + rise)
                .reduce(f32::max);
            match floor {
                Some(top) => (top, 0.0, true),
                None => (z + rise, speed, false),
            }
        } else {
            let ceiling = under
                .map(|other| other.span.bottom)
                .filter(|&bottom| bottom >= span.top - HEIGHT_SKIN && bottom <= span.top + rise)
                .reduce(f32::min);
            match ceiling {
                Some(bottom) => (bottom - (span.top - span.bottom), 0.0, false),
                None => (z + rise, speed, false),
            }
        }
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
                .push((found, self.bodies[self.slots[slot_index(found)].body]));
        }
        // The large bodies and the strays are few, but each is far from most bodies: only those
        // whose bounds reach the area are kept.
        let reach = Vec2::splat(distance) + shape.reach();
        for &body in self.large.iter().chain(&self.strays) {
            let apart = (self.bodies[body].point - point).abs();
            if apart.cmple(reach + self.bodies[body].shape.reach()).all() {
                self.candidates
                    .push((self.entities[body], self.bodies[body]));
            }
        }
        self.candidates.retain(|&(found, _)| found != entity);
        // A stray may also be found by the index, at the point it left.
        self.candidates.sort_unstable_by_key(|&(found, _)| found);
        self.candidates.dedup_by_key(|&mut (found, _)| found);
    }

    /// The push that takes a body of shape `shape` at `point`, rising `height` from `z`, out of
    /// the candidate it overlaps most, if it overlaps one: by the shortest way, on the ground
    /// plane, up onto it or down under it. It goes up or down only to a height where no other
    /// candidate is, so that a body caught between a floor and a ceiling too low for it is
    /// pushed out on the ground plane rather than from one to the other.
    fn push_out(&self, shape: Rounded, point: Vec2, z: f32, height: f32) -> Option<Push> {
        let span = Span::new(z, height);
        let fits = |to: f32| {
            let moved = Span::new(to, height);
            self.candidates.iter().all(|(_, other)| {
                !moved.overlaps(other.span)
                    || shape.sum(other.shape).distance(point - other.point).0 >= 0.0
            })
        };
        let mut deepest: Option<(f32, Push)> = None;
        for (_, other) in &self.candidates {
            let other_span = other.span;
            if !span.overlaps(other_span) {
                continue;
            }
            let sum = shape.sum(other.shape);
            let (distance, normal) = sum.distance(point - other.point);
            if distance >= 0.0 {
                continue;
            }
            // The tops and bottoms are exact, unlike a contact on the ground plane: a body pushed
            // up stands on the other, without a gap.
            let (to_up, to_down) = (other_span.top, other_span.bottom - (span.top - span.bottom));
            // A body that covers every height can only be pushed on the ground plane.
            let reach = |depth: f32, to: f32| {
                if depth.is_finite() && fits(to) {
                    depth
                } else {
                    f32::INFINITY
                }
            };
            let up = reach(other_span.top - span.bottom, to_up);
            let down = reach(span.top - other_span.bottom, to_down);
            let (depth, push) = if -distance <= up.min(down) {
                (-distance, Push::Plane(normal * (SKIN - distance)))
            } else if up <= down {
                (up, Push::To(to_up))
            } else {
                (down, Push::To(to_down))
            };
            if deepest.is_none_or(|(deepest, _)| depth > deepest) {
                deepest = Some((depth, push));
            }
        }
        deepest.map(|(_, push)| push)
    }

    /// Moves a body of shape `shape`, covering `span`, from `point` by `motion`, until it meets a
    /// candidate, then along it, and returns where it ends.
    fn slide(&self, shape: Rounded, span: Span, mut point: Vec2, mut motion: Vec2) -> Vec2 {
        let mut previous_normal: Option<Vec2> = None;
        for _ in 0..MAX_SLIDES {
            let length = motion.length();
            if length < MIN_MOTION {
                break;
            }
            let Some(hit) = self.first_hit(shape, span, point, motion) else {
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

    /// The first candidate a body of shape `shape`, covering `span`, meets going from `point` by
    /// `motion`: the one of the smallest entity on a tie.
    fn first_hit(&self, shape: Rounded, span: Span, point: Vec2, motion: Vec2) -> Option<Hit> {
        let mut first: Option<Hit> = None;
        for (_, other) in &self.candidates {
            if !span.overlaps(other.span) {
                continue;
            }
            if let Some(hit) = shape.sum(other.shape).cast(point - other.point, motion)
                && first.is_none_or(|first| hit.time < first.time)
            {
                first = Some(hit);
            }
        }
        first
    }

    /// Fills `sensor` with the bodies but `entity` that overlap it at `position`, where they
    /// ended the step.
    fn sense(&mut self, entity: Entity, position: WorldPos, sensor: &mut Sensor) {
        let shape = sensor.shape.rounded();
        let span = Span::new(position.0.z, sensor.height);
        let point = position.0.truncate();
        self.find_candidates(entity, shape, point, 0.0);
        self.inside.clear();
        for &(found, ref body) in &self.candidates {
            if span.overlaps(body.span)
                && shape.sum(body.shape).distance(body.point - point).0 < 0.0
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

/// Moves the entities that have a [`Position`] and a [`Velocity`] or a [`Gravity`], for one
/// tick: by their velocity on the ground plane, then up or down by their vertical speed. Those
/// that have a [`Collider`] stop against the other bodies and slide along them, land on the
/// bodies under them, and stop under the bodies over them.
///
/// The engine runs it in the tick schedule, after the systems of the game, then
/// [`update_sensors`].
pub fn move_bodies(
    mut colliders: Query<(Entity, &Collider)>,
    mut velocities: Query<(Entity, &Velocity)>,
    mut gravities: Query<(Entity, &mut Gravity)>,
    mut positions: Query<(Entity, &mut Position)>,
    mut physics: ResMut<Physics>,
) {
    let physics = &mut *physics;
    physics.clear();
    for (entity, collider) in &mut colliders {
        physics.add_body(entity, collider);
    }
    for (entity, velocity) in &mut velocities {
        physics.add_velocity(entity, *velocity);
    }
    for (entity, gravity) in &mut gravities {
        physics.add_gravity(entity, gravity.speed);
    }
    for (entity, position) in &mut positions {
        physics.place(entity, position.current);
    }
    physics.move_all();
    for (entity, position) in &mut positions {
        if let Some(end) = physics.end_of(entity) {
            position.current = WorldPos(end);
        }
    }
    for (entity, gravity) in &mut gravities {
        if let Some((speed, on_ground)) = physics.fall_of(entity) {
            gravity.set(speed, on_ground);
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
        physics.sense(entity, position.current, sensor);
    }
}
