//! A long, seeded sequence of random operations, checked against a plain model of what the world should hold.

use fresnel_ecs::{Entity, QueryState, World};

use crate::common::{Frozen, Health, Team, scaled};

/// Operations run by the test.
const OPERATION_COUNT: usize = scaled(20_000, 500);
/// Every this many operations, every entity is checked against the model.
const CHECK_INTERVAL: usize = scaled(500, 100);
/// Seed of the operation sequence: the test is the same at every run.
const SEED: u64 = 0x9E37_79B9_7F4A_7C15;
/// The three shifts of Marsaglia's xorshift64 generator.
const XORSHIFT_SHIFTS: (u32, u32, u32) = (13, 7, 17);
/// Number of distinct operations [`step`] chooses from.
const OPERATION_KINDS: u64 = 8;

/// A small deterministic random generator (xorshift64): tests must not depend on OS randomness.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        let (left, right, last) = XORSHIFT_SHIFTS;
        self.0 ^= self.0 << left;
        self.0 ^= self.0 >> right;
        self.0 ^= self.0 << last;
        self.0
    }

    /// A number in `0..bound`.
    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    fn health(&mut self) -> Health {
        Health(self.next() as u32)
    }

    fn team(&mut self) -> Team {
        Team(self.next() as u8)
    }
}

/// What an entity should hold.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Expected {
    health: Option<Health>,
    team: Option<Team>,
    is_frozen: bool,
}

/// What [`Model::query`] yields for each entity.
type Everything = (
    Entity,
    Option<&'static Health>,
    Option<&'static Team>,
    Option<&'static Frozen>,
);

/// The world under test, and what each of its live entities should hold.
struct Model {
    world: World,
    live: Vec<(Entity, Expected)>,
    despawned: Vec<Entity>,
    /// A query over every entity, created with the world and reused throughout: its cache of archetypes is
    /// updated as operations create them.
    query: QueryState<Everything>,
}

impl Model {
    fn new() -> Self {
        let mut world = World::new();
        let query = QueryState::new(&mut world);
        Self {
            world,
            live: Vec::new(),
            despawned: Vec::new(),
            query,
        }
    }

    fn spawn(&mut self, random: &mut Random) {
        let (health, team) = (random.health(), random.team());
        let (entity, expected) = match random.below(3) {
            0 => (self.world.spawn(()), Expected::default()),
            1 => (
                self.world.spawn((health,)),
                Expected {
                    health: Some(health),
                    ..Expected::default()
                },
            ),
            _ => (
                self.world.spawn((team, health)),
                Expected {
                    health: Some(health),
                    team: Some(team),
                    is_frozen: false,
                },
            ),
        };
        self.live.push((entity, expected));
    }

    fn despawn(&mut self, index: usize) {
        let (entity, _) = self.live.swap_remove(index);
        self.world
            .despawn(entity)
            .expect("the model's entities are alive");
        self.despawned.push(entity);
    }

    /// Runs operation `kind` on the live entity `index`.
    fn change(&mut self, index: usize, kind: u64, random: &mut Random) {
        let (entity, expected) = &mut self.live[index];
        let world = &mut self.world;
        let alive = "the model's entities are alive";
        match kind {
            2 => {
                let health = random.health();
                assert_eq!(world.insert(*entity, health).expect(alive), expected.health);
                expected.health = Some(health);
            }
            3 => assert_eq!(
                world.remove::<Health>(*entity).expect(alive),
                expected.health.take()
            ),
            4 => {
                let team = random.team();
                assert_eq!(world.insert(*entity, team).expect(alive), expected.team);
                expected.team = Some(team);
            }
            5 => assert_eq!(
                world.remove::<Team>(*entity).expect(alive),
                expected.team.take()
            ),
            6 => {
                let was_frozen = world.insert(*entity, Frozen).expect(alive).is_some();
                assert_eq!(was_frozen, expected.is_frozen);
                expected.is_frozen = true;
            }
            _ => {
                let was_frozen = world.remove::<Frozen>(*entity).expect(alive).is_some();
                assert_eq!(was_frozen, expected.is_frozen);
                expected.is_frozen = false;
            }
        }
    }

    fn step(&mut self, random: &mut Random) {
        let kind = random.next() % OPERATION_KINDS;
        if kind == 0 || self.live.is_empty() {
            self.spawn(random);
        } else if kind == 1 {
            let index = random.below(self.live.len());
            self.despawn(index);
        } else {
            let index = random.below(self.live.len());
            self.change(index, kind, random);
        }
    }

    fn check(&mut self) {
        assert_eq!(self.world.len(), self.live.len());
        self.check_query();
        for &(entity, expected) in &self.live {
            let actual = Expected {
                health: self.world.get::<Health>(entity).copied(),
                team: self.world.get::<Team>(entity).copied(),
                is_frozen: self.world.get::<Frozen>(entity).is_some(),
            };
            assert_eq!(actual, expected, "components of {entity}");
        }
        assert!(
            self.despawned
                .iter()
                .all(|&entity| !self.world.is_alive(entity))
        );
    }

    /// Checks that the query visits every live entity once, and yields what the model expects.
    fn check_query(&mut self) {
        let mut actual: Vec<_> = self
            .query
            .iter(&self.world)
            .map(|(entity, health, team, frozen)| {
                let expected = Expected {
                    health: health.copied(),
                    team: team.copied(),
                    is_frozen: frozen.is_some(),
                };
                (entity, expected)
            })
            .collect();
        actual.sort_unstable_by_key(|&(entity, _)| entity);
        let mut expected = self.live.clone();
        expected.sort_unstable_by_key(|&(entity, _)| entity);
        assert_eq!(actual, expected);
    }
}

#[test]
fn random_operations_match_the_model() {
    let mut random = Random(SEED);
    let mut model = Model::new();
    for operation in 1..=OPERATION_COUNT {
        model.step(&mut random);
        if operation % CHECK_INTERVAL == 0 {
            model.check();
        }
    }
    model.check();
}
