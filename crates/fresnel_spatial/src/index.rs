//! The spatial index: the entities near a point or inside an area of the ground plane.
//!
//! The index is a spatial hash: the ground plane is cut into square cells, and each cell is
//! hashed into one of a number of buckets that grows with the number of entities. A rebuild
//! sorts the entities by bucket with a counting sort, into arrays read in linear passes; a query
//! visits the buckets of the cells it covers, and skips the entities of the other cells that
//! share them. The hash keeps the index small whatever the size of the world, and the rebuild
//! needs no change tracking from the ECS: it starts again from the positions each time.

use fresnel_ecs::{Entity, Query, ResMut, Resource};
use fresnel_math::{Vec2, WorldPos};

use crate::Position;

/// The side of a cell of the index by default, in tiles.
pub const DEFAULT_CELL_SIZE: f32 = 4.0;

/// The multipliers that spread the cells over the buckets, from the spatial hash of Teschner et
/// al., "Optimized Spatial Hashing for Collision Detection of Deformable Objects" (2003).
const HASH_X: u32 = 73_856_093;
/// See [`HASH_X`].
const HASH_Y: u32 = 19_349_663;

/// 2^64 divided by the golden ratio: multiplying by it carries every bit of a hash into the high
/// half of the product, which picks the bucket (Knuth's multiplicative hashing).
const GOLDEN_RATIO_64: u64 = 0x9E37_79B9_7F4A_7C15;

/// An axis-aligned rectangle of the ground plane, in world space: `x` and `y` lie on the ground,
/// whatever the height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundRect {
    /// The corner with the smallest `x` and `y`.
    pub min: Vec2,
    /// The corner with the largest `x` and `y`.
    pub max: Vec2,
}

impl GroundRect {
    /// The rectangle between two opposite corners, in any order.
    #[must_use]
    pub fn new(corner: Vec2, opposite: Vec2) -> Self {
        Self {
            min: corner.min(opposite),
            max: corner.max(opposite),
        }
    }

    /// Whether `point` lies in the rectangle, its edges included.
    #[must_use]
    pub fn contains(&self, point: Vec2) -> bool {
        point.cmpge(self.min).all() && point.cmple(self.max).all()
    }
}

/// The settings of a [`SpatialIndex`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialConfig {
    /// The side of a cell, in tiles: about the distance of the usual queries.
    pub cell_size: f32,
}

impl Default for SpatialConfig {
    fn default() -> Self {
        Self {
            cell_size: DEFAULT_CELL_SIZE,
        }
    }
}

/// Finds quickly the entities near a point or inside an area of the ground plane, by their
/// [`Position`], instead of going through every entity.
///
/// The index holds the positions of its last rebuild: the engine rebuilds it with
/// [`index_positions`] at the start of each tick and of each frame, so an entity spawned, moved
/// or despawned during a schedule shows up there at the start of the next one. Snapshots do not
/// capture it, since it is rebuilt from the positions they capture.
///
/// The queries look at the ground plane only, `x` and `y`: the height `z` is left to the caller.
///
/// ```
/// use fresnel_ecs::World;
/// use fresnel_math::{Vec2, WorldPos};
/// use fresnel_spatial::{GroundRect, Position, SpatialConfig, SpatialIndex};
///
/// let mut world = World::new();
/// let near = world.spawn(Position::new(WorldPos::new(1.0, 0.0, 0.0)));
/// let far = world.spawn(Position::new(WorldPos::new(20.0, 0.0, 0.0)));
///
/// let mut index = SpatialIndex::new(SpatialConfig::default());
/// index.rebuild([(near, WorldPos::new(1.0, 0.0, 0.0)), (far, WorldPos::new(20.0, 0.0, 0.0))]);
///
/// assert_eq!(index.near(Vec2::ZERO, 2.0).collect::<Vec<_>>(), [near]);
/// let area = GroundRect::new(Vec2::new(10.0, -5.0), Vec2::new(30.0, 5.0));
/// assert_eq!(index.within(area).collect::<Vec<_>>(), [far]);
/// ```
pub struct SpatialIndex {
    /// One over the side of a cell, in cells per tile.
    cells_per_tile: f32,
    /// The entities, sorted by bucket.
    entities: Vec<Entity>,
    /// The point of the ground plane of each entity, in the order of `entities`.
    points: Vec<Vec2>,
    /// The cell of each entity, in the order of `entities`.
    cells: Vec<[i32; 2]>,
    /// The entities of bucket `b` are at `starts[b]..starts[b + 1]`; there is one bucket per
    /// entity, rounded up to a power of two.
    starts: Vec<usize>,
    /// The number of buckets minus one: the bits of a hash that pick a bucket.
    bucket_mask: usize,
    /// The smallest cell that holds an entity, on each axis.
    min_cell: [i32; 2],
    /// The largest cell that holds an entity, on each axis.
    max_cell: [i32; 2],
    /// The buffers of a rebuild, kept so that the next one does not allocate.
    scratch: Scratch,
}

/// The buffers of a rebuild of a [`SpatialIndex`].
#[derive(Default)]
struct Scratch {
    /// The entities and their points, in the order they were given.
    entities: Vec<Entity>,
    /// See `entities`.
    points: Vec<Vec2>,
    /// The cell of each entity given.
    cells: Vec<[i32; 2]>,
    /// The bucket of each entity given.
    buckets: Vec<usize>,
    /// Where the next entity of each bucket goes, during the counting sort.
    cursors: Vec<usize>,
    /// For each place in the sorted arrays, the entity given that goes there.
    order: Vec<usize>,
}

impl SpatialIndex {
    /// An empty index, with the settings `config`.
    ///
    /// # Panics
    ///
    /// Panics if the side of a cell is not a positive and finite number.
    #[must_use]
    pub fn new(config: SpatialConfig) -> Self {
        assert!(
            config.cell_size.is_finite() && config.cell_size > 0.0,
            "the side of a cell should be positive and finite, not {}",
            config.cell_size
        );
        Self {
            cells_per_tile: config.cell_size.recip(),
            entities: Vec::new(),
            points: Vec::new(),
            cells: Vec::new(),
            // One empty bucket: its start and its end.
            starts: vec![0, 0],
            bucket_mask: 0,
            min_cell: [i32::MAX; 2],
            max_cell: [i32::MIN; 2],
            scratch: Scratch::default(),
        }
    }

    /// The number of entities in the index.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Whether the index holds no entity.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Replaces the content of the index with `positions`: each entity and its position.
    ///
    /// It costs one linear pass over the entities, and allocates only when there are more of them
    /// than in any rebuild before.
    pub fn rebuild(&mut self, positions: impl IntoIterator<Item = (Entity, WorldPos)>) {
        let scratch = &mut self.scratch;
        scratch.entities.clear();
        scratch.points.clear();
        scratch.cells.clear();
        let mut min_cell = [i32::MAX; 2];
        let mut max_cell = [i32::MIN; 2];
        for (entity, position) in positions {
            let point = position.0.truncate();
            let cell = cell_of(point, self.cells_per_tile);
            min_cell = [min_cell[0].min(cell[0]), min_cell[1].min(cell[1])];
            max_cell = [max_cell[0].max(cell[0]), max_cell[1].max(cell[1])];
            scratch.entities.push(entity);
            scratch.points.push(point);
            scratch.cells.push(cell);
        }
        self.min_cell = min_cell;
        self.max_cell = max_cell;

        // Counting sort by bucket: count the entities of each bucket, turn the counts into the
        // start of each bucket, then place each entity at the next free place of its bucket.
        let bucket_count = scratch.entities.len().next_power_of_two();
        let mask = bucket_count - 1;
        self.bucket_mask = mask;
        scratch.buckets.clear();
        scratch
            .buckets
            .extend(scratch.cells.iter().map(|&cell| bucket_of(cell, mask)));
        self.starts.clear();
        self.starts.resize(bucket_count + 1, 0);
        for &bucket in &scratch.buckets {
            self.starts[bucket + 1] += 1;
        }
        let mut total = 0;
        for start in &mut self.starts {
            total += *start;
            *start = total;
        }
        scratch.cursors.clear();
        scratch
            .cursors
            .extend_from_slice(&self.starts[..bucket_count]);
        scratch.order.clear();
        scratch.order.resize(scratch.entities.len(), 0);
        for (given, &bucket) in scratch.buckets.iter().enumerate() {
            scratch.order[scratch.cursors[bucket]] = given;
            scratch.cursors[bucket] += 1;
        }

        self.entities.clear();
        self.entities
            .extend(scratch.order.iter().map(|&given| scratch.entities[given]));
        self.points.clear();
        self.points
            .extend(scratch.order.iter().map(|&given| scratch.points[given]));
        self.cells.clear();
        self.cells
            .extend(scratch.order.iter().map(|&given| scratch.cells[given]));
    }

    /// The entities whose point on the ground plane is at most `distance` tiles away from
    /// `point`, in no particular order. A negative or NaN distance finds none.
    pub fn near(&self, point: Vec2, distance: f32) -> impl Iterator<Item = Entity> + '_ {
        let reach = Vec2::splat(distance);
        let bounds = (distance >= 0.0).then(|| GroundRect::new(point - reach, point + reach));
        let distance_squared = distance * distance;
        self.hits(bounds, move |candidate| {
            candidate.distance_squared(point) <= distance_squared
        })
    }

    /// The entities whose point on the ground plane lies in `area`, its edges included, in no
    /// particular order.
    pub fn within(&self, area: GroundRect) -> impl Iterator<Item = Entity> + '_ {
        self.hits(Some(area), move |candidate| area.contains(candidate))
    }

    /// The entities of the cells that `bounds` covers whose point passes `test`: none without
    /// bounds.
    fn hits<F: Fn(Vec2) -> bool>(&self, bounds: Option<GroundRect>, test: F) -> Hits<'_, F> {
        let Some(bounds) = bounds else {
            return Hits::done(self, test);
        };
        let low = cell_of(bounds.min, self.cells_per_tile);
        let high = cell_of(bounds.max, self.cells_per_tile);
        let low = [low[0].max(self.min_cell[0]), low[1].max(self.min_cell[1])];
        let high = [high[0].min(self.max_cell[0]), high[1].min(self.max_cell[1])];
        if low[0] > high[0] || low[1] > high[1] {
            return Hits::done(self, test);
        }
        let mut hits = Hits {
            low_x: low[0],
            high,
            cell: low,
            ..Hits::done(self, test)
        };
        // Saturates for the areas that cover cells as far apart as the cast of `cell_of` allows.
        let cell_count = (i64::from(high[0]) - i64::from(low[0]) + 1)
            .saturating_mul(i64::from(high[1]) - i64::from(low[1]) + 1);
        let bucket_count = self.bucket_mask + 1;
        // When the area covers at least as many cells as there are buckets, visiting each cell
        // reads every bucket at least once: one pass over every entity costs less.
        if usize::try_from(cell_count).is_ok_and(|count| count < bucket_count) {
            hits.walk = Walk::Cells;
            hits.enter_cell();
        } else {
            hits.walk = Walk::All;
            hits.end = self.entities.len();
        }
        hits
    }
}

impl Resource for SpatialIndex {}

/// How a query goes through the entities of a [`SpatialIndex`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Walk {
    /// Through the buckets of the cells it covers, one cell after the other.
    Cells,
    /// Through every entity, once.
    All,
    /// It has no entity left to visit.
    Done,
}

/// The entities a query of a [`SpatialIndex`] finds.
struct Hits<'a, F> {
    index: &'a SpatialIndex,
    /// Whether the point of an entity of the cells visited is in the shape of the query.
    test: F,
    walk: Walk,
    /// The first cell of each row the query covers, on the `x` axis.
    low_x: i32,
    /// The last cell the query covers, on each axis.
    high: [i32; 2],
    /// The cell visited, when the walk goes through cells.
    cell: [i32; 2],
    /// The next entity of the index to look at.
    next: usize,
    /// The end of the entities to look at in the cell visited, or of every entity.
    end: usize,
}

impl<'a, F> Hits<'a, F> {
    /// A query of `index` that finds nothing.
    fn done(index: &'a SpatialIndex, test: F) -> Self {
        Self {
            index,
            test,
            walk: Walk::Done,
            low_x: 0,
            high: [0; 2],
            cell: [0; 2],
            next: 0,
            end: 0,
        }
    }

    /// Gets ready to look at the entities of the bucket of the cell visited.
    fn enter_cell(&mut self) {
        let bucket = bucket_of(self.cell, self.index.bucket_mask);
        self.next = self.index.starts[bucket];
        self.end = self.index.starts[bucket + 1];
    }

    /// Moves to the next cell the query covers, row by row, and returns whether there is one.
    fn next_cell(&mut self) -> bool {
        if self.walk != Walk::Cells {
            return false;
        }
        if self.cell[0] < self.high[0] {
            self.cell[0] += 1;
        } else if self.cell[1] < self.high[1] {
            self.cell = [self.low_x, self.cell[1] + 1];
        } else {
            self.walk = Walk::Done;
            return false;
        }
        self.enter_cell();
        true
    }
}

impl<F: Fn(Vec2) -> bool> Iterator for Hits<'_, F> {
    type Item = Entity;

    fn next(&mut self) -> Option<Entity> {
        let index = self.index;
        match self.walk {
            Walk::Cells => loop {
                // The bucket of a cell may hold entities of other cells, which another cell of
                // the query may share: only the entities of the cell visited count, so that none
                // is found twice.
                while self.next < self.end {
                    let entity = self.next;
                    self.next += 1;
                    if index.cells[entity] == self.cell && (self.test)(index.points[entity]) {
                        return Some(index.entities[entity]);
                    }
                }
                if !self.next_cell() {
                    return None;
                }
            },
            Walk::All => {
                while self.next < self.end {
                    let entity = self.next;
                    self.next += 1;
                    if (self.test)(index.points[entity]) {
                        return Some(index.entities[entity]);
                    }
                }
                self.walk = Walk::Done;
                None
            }
            Walk::Done => None,
        }
    }
}

/// The cell of the ground plane that holds `point`.
fn cell_of(point: Vec2, cells_per_tile: f32) -> [i32; 2] {
    let cell = (point * cells_per_tile).floor();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the cast saturates, which merges the cells far beyond any world into the last one"
    )]
    [cell.x as i32, cell.y as i32]
}

/// The bucket of `cell`, among `mask + 1` buckets, a power of two.
fn bucket_of(cell: [i32; 2], mask: usize) -> usize {
    let hash =
        cell[0].cast_unsigned().wrapping_mul(HASH_X) ^ cell[1].cast_unsigned().wrapping_mul(HASH_Y);
    // The low bits of `hash` depend only on the low bits of the cell: the high half of the mixed
    // hash depends on all of them, so that the cells spread over every bucket.
    let mixed = (u64::from(hash).wrapping_mul(GOLDEN_RATIO_64) >> 32) as usize;
    mixed & mask
}

/// Rebuilds the [`SpatialIndex`] from the [`Position`] of every entity.
///
/// The engine runs it first in the tick schedule and in the frame schedule: games do not add it.
pub fn index_positions(mut positions: Query<(Entity, &Position)>, mut index: ResMut<SpatialIndex>) {
    index.rebuild(
        positions
            .iter_mut()
            .map(|(entity, position)| (entity, position.current)),
    );
}

#[cfg(test)]
mod tests {
    use fresnel_ecs::{Schedule, World};
    use fresnel_jobs::{JobConfig, JobSystem};

    use super::*;

    /// A small generator of pseudo-random numbers, so that the tests give the same points on
    /// every run.
    struct Lcg(u64);

    impl Lcg {
        /// A number between `low` and `high`.
        fn between(&mut self, low: f32, high: f32) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            #[expect(clippy::cast_precision_loss, reason = "24 bits fit in an f32")]
            let unit = (self.0 >> 40) as f32 / (1u64 << 24) as f32;
            low + unit * (high - low)
        }
    }

    /// A world of `count` entities spread over a square of `side` tiles centred on the origin,
    /// at random heights.
    fn scattered_world(count: usize, side: f32) -> World {
        let mut world = World::new();
        let mut random = Lcg(7);
        let half = side / 2.0;
        for _ in 0..count {
            let position = WorldPos::new(
                random.between(-half, half),
                random.between(-half, half),
                random.between(0.0, 3.0),
            );
            world.spawn(Position::new(position));
        }
        world
    }

    /// The positions of every entity of `world`.
    fn positions(world: &mut World) -> Vec<(Entity, WorldPos)> {
        world
            .query::<(Entity, &Position)>()
            .map(|(entity, position)| (entity, position.current))
            .collect()
    }

    /// `entities`, sorted, to compare without their order.
    fn sorted(entities: impl Iterator<Item = Entity>) -> Vec<Entity> {
        let mut entities: Vec<_> = entities.collect();
        entities.sort_unstable();
        entities
    }

    #[test]
    fn near_finds_what_a_scan_of_every_entity_finds() {
        let mut world = scattered_world(2_000, 60.0);
        let positions = positions(&mut world);
        let mut index = SpatialIndex::new(SpatialConfig::default());
        index.rebuild(positions.iter().copied());
        let mut random = Lcg(11);
        for _ in 0..200 {
            let point = Vec2::new(random.between(-40.0, 40.0), random.between(-40.0, 40.0));
            let distance = random.between(0.0, 12.0);
            let expected = sorted(positions.iter().filter_map(|&(entity, position)| {
                (position.0.truncate().distance_squared(point) <= distance * distance)
                    .then_some(entity)
            }));
            assert_eq!(sorted(index.near(point, distance)), expected);
        }
    }

    #[test]
    fn within_finds_what_a_scan_of_every_entity_finds() {
        let mut world = scattered_world(2_000, 60.0);
        let positions = positions(&mut world);
        let mut index = SpatialIndex::new(SpatialConfig::default());
        index.rebuild(positions.iter().copied());
        let mut random = Lcg(13);
        for _ in 0..200 {
            let area = GroundRect::new(
                Vec2::new(random.between(-40.0, 40.0), random.between(-40.0, 40.0)),
                Vec2::new(random.between(-40.0, 40.0), random.between(-40.0, 40.0)),
            );
            let expected = sorted(positions.iter().filter_map(|&(entity, position)| {
                area.contains(position.0.truncate()).then_some(entity)
            }));
            assert_eq!(sorted(index.within(area)), expected);
        }
    }

    #[test]
    fn the_queries_ignore_the_height() {
        let mut world = World::new();
        let high = world.spawn(Position::new(WorldPos::new(1.0, 1.0, 50.0)));
        let mut index = SpatialIndex::new(SpatialConfig::default());
        index.rebuild(positions(&mut world));
        assert_eq!(sorted(index.near(Vec2::ONE, 0.0)), [high]);
        let area = GroundRect::new(Vec2::ZERO, Vec2::ONE);
        assert_eq!(sorted(index.within(area)), [high]);
    }

    #[test]
    fn the_edges_of_the_shapes_count() {
        let mut world = World::new();
        let entity = world.spawn(Position::new(WorldPos::new(3.0, 0.0, 0.0)));
        let mut index = SpatialIndex::new(SpatialConfig::default());
        index.rebuild(positions(&mut world));
        assert_eq!(sorted(index.near(Vec2::ZERO, 3.0)), [entity]);
        let area = GroundRect::new(Vec2::new(3.0, 0.0), Vec2::new(5.0, 2.0));
        assert_eq!(sorted(index.within(area)), [entity]);
    }

    #[test]
    fn a_negative_or_nan_distance_finds_nothing() {
        let mut world = scattered_world(10, 4.0);
        let mut index = SpatialIndex::new(SpatialConfig::default());
        index.rebuild(positions(&mut world));
        assert_eq!(index.near(Vec2::ZERO, -1.0).count(), 0);
        // Inside one cell, where both corners of a reversed square would fall in the same cell.
        let entity = world.spawn(Position::new(WorldPos::new(2.0, 2.0, 0.0)));
        index.rebuild(positions(&mut world));
        assert_eq!(sorted(index.near(Vec2::splat(2.0), 0.0)), [entity]);
        assert_eq!(index.near(Vec2::splat(2.0), -1.0).count(), 0);
        assert_eq!(index.near(Vec2::splat(2.0), f32::NAN).count(), 0);
    }

    #[test]
    fn an_empty_index_finds_nothing() {
        let mut index = SpatialIndex::new(SpatialConfig::default());
        assert_eq!(index.near(Vec2::ZERO, 100.0).count(), 0);
        index.rebuild([]);
        assert!(index.is_empty());
        let area = GroundRect::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        assert_eq!(index.within(area).count(), 0);
    }

    #[test]
    fn far_entities_are_found_once() {
        let mut world = World::new();
        let points = [
            WorldPos::new(-1.0e9, 1.0e9, 0.0),
            WorldPos::new(f32::MAX, f32::MIN, 0.0),
            WorldPos::new(f32::MIN, f32::MAX, 0.0),
            WorldPos::new(0.5, 0.5, 0.0),
        ];
        let entities: Vec<_> = points
            .iter()
            .map(|&point| world.spawn(Position::new(point)))
            .collect();
        let mut index = SpatialIndex::new(SpatialConfig::default());
        index.rebuild(positions(&mut world));
        let everywhere = GroundRect::new(Vec2::splat(f32::MIN), Vec2::splat(f32::MAX));
        assert_eq!(
            sorted(index.within(everywhere)),
            sorted(entities.into_iter())
        );
    }

    #[test]
    fn the_index_follows_spawns_moves_and_despawns() {
        let jobs = JobSystem::new(JobConfig::default()).unwrap();
        let mut world = World::new();
        world.insert_resource(SpatialIndex::new(SpatialConfig::default()));
        let mut schedule = Schedule::new();
        schedule.add_system(index_positions);
        let near_origin = |world: &World| {
            let index = world.resource::<SpatialIndex>().unwrap();
            sorted(index.near(Vec2::ZERO, 1.0))
        };

        let first = world.spawn(Position::new(WorldPos::ZERO));
        let second = world.spawn(Position::new(WorldPos::new(10.0, 0.0, 0.0)));
        schedule.run(&mut world, &jobs);
        assert_eq!(near_origin(&world), [first]);

        world.get_mut::<Position>(second).unwrap().current = WorldPos::new(0.5, 0.0, 0.0);
        schedule.run(&mut world, &jobs);
        assert_eq!(near_origin(&world), sorted([first, second].into_iter()));

        world.despawn(first);
        schedule.run(&mut world, &jobs);
        assert_eq!(near_origin(&world), [second]);
    }

    #[test]
    #[should_panic(expected = "the side of a cell should be positive and finite")]
    fn a_cell_has_a_positive_side() {
        let _ = SpatialIndex::new(SpatialConfig { cell_size: 0.0 });
    }
}
