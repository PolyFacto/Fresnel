//! Tests of capturing the state of a world in a snapshot and restoring it.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use fresnel_ecs::{Component, Entity, Resource, Snapshot, SnapshotMode, World};

#[derive(Clone, Debug, PartialEq)]
struct Position(i32);
impl Component for Position {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
}

#[derive(Clone, Debug, PartialEq)]
struct Velocity(i32);
impl Component for Velocity {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
}

/// A component of the presentation, which snapshots leave out.
#[derive(Debug, PartialEq)]
struct Sparkle(i32);
impl Component for Sparkle {}

#[derive(Clone, Debug, PartialEq)]
struct Score(u32);
impl Resource for Score {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
}

/// A resource of the presentation, which snapshots leave out.
#[derive(Debug, PartialEq)]
struct Frame(u32);
impl Resource for Frame {}

#[test]
fn restoring_gives_back_the_captured_values() {
    let mut world = World::new();
    let ball = world.spawn((Position(1), Velocity(2)));
    world.insert_resource(Score(3));
    let snapshot = world.snapshot();

    world.get_mut::<Position>(ball).unwrap().0 = 10;
    world.get_mut::<Velocity>(ball).unwrap().0 = 20;
    world.resource_mut::<Score>().unwrap().0 = 30;
    world.restore(&snapshot);

    assert_eq!(world.get::<Position>(ball), Some(&Position(1)));
    assert_eq!(world.get::<Velocity>(ball), Some(&Velocity(2)));
    assert_eq!(world.resource::<Score>(), Some(&Score(3)));
}

#[test]
fn restoring_gives_back_the_entities_and_their_handles() {
    let mut world = World::new();
    let kept = world.spawn(Position(1));
    let despawned = world.spawn(Position(2));
    let snapshot = world.snapshot();

    let first_spawned = world.spawn(Position(3));
    world.despawn(despawned);
    let reusing = world.spawn(Position(4));
    world.restore(&snapshot);

    assert_eq!(world.len(), 2);
    assert!(world.contains(kept));
    assert!(world.contains(despawned));
    assert!(!world.contains(first_spawned));
    assert!(!world.contains(reusing));
    assert_eq!(world.get::<Position>(despawned), Some(&Position(2)));
    assert_eq!(world.spawn(Position(5)), first_spawned);
}

#[test]
fn restoring_gives_back_the_captured_components() {
    let mut world = World::new();
    let added = world.spawn(Position(1));
    let removed = world.spawn((Position(2), Velocity(3)));
    let snapshot = world.snapshot();

    world.insert(added, Velocity(4));
    world.remove::<Velocity>(removed);
    world.restore(&snapshot);

    assert_eq!(world.get::<Velocity>(added), None);
    assert_eq!(world.get::<Velocity>(removed), Some(&Velocity(3)));
    let mut visited: Vec<_> = world
        .query::<(Entity, &Position, &Velocity)>()
        .map(|(entity, position, velocity)| (entity, position.0, velocity.0))
        .collect();
    visited.sort_unstable();
    assert_eq!(visited, vec![(removed, 2, 3)]);
}

#[test]
fn restoring_leaves_out_the_components_snapshots_do_not_capture() {
    let mut world = World::new();
    let kept = world.spawn((Position(1), Sparkle(1)));
    let despawned = world.spawn((Position(2), Sparkle(2)));
    let snapshot = world.snapshot();

    world.get_mut::<Sparkle>(kept).unwrap().0 = 10;
    world.get_mut::<Position>(kept).unwrap().0 = 10;
    world.despawn(despawned);
    let spawned = world.spawn((Position(3), Sparkle(3)));
    world.restore(&snapshot);

    assert_eq!(world.get::<Sparkle>(kept), Some(&Sparkle(10)));
    assert_eq!(world.get::<Position>(kept), Some(&Position(1)));
    assert_eq!(world.get::<Sparkle>(despawned), None);
    assert_eq!(world.get::<Position>(despawned), Some(&Position(2)));
    assert!(!world.contains(spawned));
}

#[test]
fn restoring_leaves_out_the_resources_snapshots_do_not_capture() {
    let mut world = World::new();
    world.insert_resource(Frame(1));
    let snapshot = world.snapshot();

    world.resource_mut::<Frame>().unwrap().0 = 2;
    world.insert_resource(Score(3));
    world.restore(&snapshot);

    assert_eq!(world.resource::<Frame>(), Some(&Frame(2)));
    assert_eq!(world.resource::<Score>(), None);

    world.insert_resource(Score(4));
    let snapshot = world.snapshot();
    world.remove_resource::<Score>();
    world.restore(&snapshot);
    assert_eq!(world.resource::<Score>(), Some(&Score(4)));
}

#[test]
fn a_snapshot_is_reused_and_restored_many_times() {
    let mut world = World::new();
    let ball = world.spawn(Position(0));
    let mut snapshot = Snapshot::new();

    for tick in 1..=3 {
        world.get_mut::<Position>(ball).unwrap().0 = tick;
        world.snapshot_to(&mut snapshot);
        world.spawn(Velocity(tick));
    }
    for _ in 0..2 {
        world.get_mut::<Position>(ball).unwrap().0 = 100;
        world.restore(&snapshot);
        assert_eq!(world.get::<Position>(ball), Some(&Position(3)));
        assert_eq!(world.query::<&Velocity>().count(), 2);
    }
}

#[test]
fn restoring_keeps_the_order_of_the_queries() {
    let mut world = World::new();
    for value in 0..8 {
        world.spawn((Position(value), Velocity(value)));
    }
    let order = |world: &mut World| -> Vec<Entity> { world.query::<Entity>().collect() };
    let before = order(&mut world);
    let snapshot = world.snapshot();

    world.despawn(before[2]);
    world.remove::<Velocity>(before[5]);
    world.spawn(Position(9));
    world.restore(&snapshot);

    assert_eq!(order(&mut world), before);
}

#[test]
#[should_panic(expected = "world that captured it")]
fn restoring_on_another_world_panics() {
    let world = World::new();
    let snapshot = world.snapshot();
    World::new().restore(&snapshot);
}

#[test]
#[should_panic(expected = "captured in full")]
fn restoring_an_empty_snapshot_panics() {
    World::new().restore(&Snapshot::new());
}

/// Counts the values of it that were dropped.
#[derive(Clone)]
struct Tracked(Arc<AtomicUsize>);
impl Component for Tracked {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn every_copy_is_dropped_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let entity = world.spawn((Tracked(Arc::clone(&drops)), Sparkle(0)));
    let snapshot = world.snapshot();

    world.despawn(entity);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    world.restore(&snapshot);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    drop(snapshot);
    assert_eq!(drops.load(Ordering::Relaxed), 2);
    drop(world);
    assert_eq!(drops.load(Ordering::Relaxed), 3);
}

/// Panics when cloned, once its shared flag is set.
struct Fragile(Arc<AtomicBool>);
impl Component for Fragile {
    const SNAPSHOT: SnapshotMode<Self> = SnapshotMode::CLONE;
}

impl Clone for Fragile {
    fn clone(&self) -> Self {
        assert!(!self.0.load(Ordering::Relaxed), "the fragile value broke");
        Self(Arc::clone(&self.0))
    }
}

#[test]
fn a_panicking_clone_while_capturing_makes_the_snapshot_unusable() {
    let broken = Arc::new(AtomicBool::new(false));
    let mut world = World::new();
    world.spawn((Position(0), Fragile(Arc::clone(&broken))));
    let mut snapshot = world.snapshot();

    broken.store(true, Ordering::Relaxed);
    let result = catch_unwind(AssertUnwindSafe(|| world.snapshot_to(&mut snapshot)));
    assert!(result.is_err(), "the panic of the clone is resumed");
    broken.store(false, Ordering::Relaxed);

    let result = catch_unwind(AssertUnwindSafe(|| world.restore(&snapshot)));
    assert!(result.is_err(), "an interrupted capture is not restored");
    assert_eq!(world.len(), 1);
}

#[test]
fn a_panicking_clone_while_restoring_leaves_the_world_empty() {
    // Without and with a change of the archetypes since the capture.
    for despawn in [false, true] {
        let broken = Arc::new(AtomicBool::new(false));
        let mut world = World::new();
        let entity = world.spawn((Position(0), Fragile(Arc::clone(&broken))));
        world.spawn((Position(1), Sparkle(1)));
        world.insert_resource(Score(1));
        let snapshot = world.snapshot();

        if despawn {
            world.despawn(entity);
        }
        broken.store(true, Ordering::Relaxed);
        let result = catch_unwind(AssertUnwindSafe(|| world.restore(&snapshot)));
        assert!(result.is_err(), "the panic of the clone is resumed");
        broken.store(false, Ordering::Relaxed);

        assert!(world.is_empty());
        assert!(!world.contains(entity));
        assert_eq!(world.query::<Entity>().count(), 0);
        let spawned = world.spawn((Position(2), Sparkle(2)));
        assert_eq!(world.get::<Position>(spawned), Some(&Position(2)));
        world.restore(&snapshot);
        assert_eq!(world.len(), 2);
        assert!(world.contains(entity));
    }
}

/// Panics when dropped, if its flag is set.
struct Bomb(bool);
impl Component for Bomb {}

impl Drop for Bomb {
    fn drop(&mut self) {
        assert!(!self.0, "the bomb went off");
    }
}

#[test]
fn a_panicking_drop_while_restoring_leaves_the_world_empty() {
    let mut world = World::new();
    let kept = world.spawn((Position(0), Bomb(false)));
    let snapshot = world.snapshot();

    world.spawn((Position(1), Bomb(true)));
    let result = catch_unwind(AssertUnwindSafe(|| world.restore(&snapshot)));
    assert!(result.is_err(), "the panic of the drop is resumed");

    assert!(world.is_empty());
    assert!(!world.contains(kept));
    assert_eq!(world.query::<Entity>().count(), 0);
    world.restore(&snapshot);
    assert_eq!(world.get::<Position>(kept), Some(&Position(0)));
    assert!(world.get::<Bomb>(kept).is_none());
}

#[test]
fn a_snapshot_captures_another_world_once_restored_on_it() {
    let mut first = World::new();
    first.spawn(Position(1));
    let mut snapshot = first.snapshot();

    let mut second = World::new();
    let ball = second.spawn((Velocity(2), Position(3)));
    second.snapshot_to(&mut snapshot);
    second.get_mut::<Position>(ball).unwrap().0 = 4;
    second.restore(&snapshot);
    assert_eq!(second.get::<Position>(ball), Some(&Position(3)));

    let result = catch_unwind(AssertUnwindSafe(|| first.restore(&snapshot)));
    assert!(
        result.is_err(),
        "the snapshot now captures the second world"
    );
}

/// The number of random changes, fewer under Miri, which is much slower.
const RANDOM_STEPS: i32 = if cfg!(miri) { 300 } else { 4000 };

/// What the test expects of one entity.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Expected {
    position: Option<i32>,
    velocity: Option<i32>,
    sparkle: Option<i32>,
}

/// A snapshot, with the entities and the score the test expects once it is restored.
type Captured = (Snapshot, Vec<(Entity, Expected)>, Option<u32>);

/// Changes a world at random, captures and restores snapshots at random, and checks the world
/// against a plain model after each step.
#[test]
fn random_snapshots_match_a_model() {
    let mut world = World::new();
    let mut model: Vec<(Entity, Expected)> = Vec::new();
    let mut snapshots: Vec<Captured> = Vec::new();
    let mut score = None;
    // A linear congruential generator: the test needs no quality, only a fixed sequence.
    let mut state: u64 = 54321;
    let mut next = |bound: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).unwrap() % bound
    };

    for value in 0..RANDOM_STEPS {
        let action = next(12);
        if action == 0 {
            let mut snapshot = if snapshots.len() < 3 {
                Snapshot::new()
            } else {
                snapshots.swap_remove(next(snapshots.len())).0
            };
            world.snapshot_to(&mut snapshot);
            snapshots.push((snapshot, model.clone(), score));
        } else if action == 1 && !snapshots.is_empty() {
            let (snapshot, then, then_score) = &snapshots[next(snapshots.len())];
            world.restore(snapshot);
            model = then
                .iter()
                .map(|&(entity, expected)| {
                    let now = model.iter().find(|(other, _)| *other == entity);
                    let sparkle = now.and_then(|(_, now)| now.sparkle);
                    (
                        entity,
                        Expected {
                            sparkle,
                            ..expected
                        },
                    )
                })
                .collect();
            score = *then_score;
        } else if action == 2 {
            if next(2) == 0 {
                let new = u32::try_from(value).unwrap();
                world.insert_resource(Score(new));
                score = Some(new);
            } else {
                world.remove_resource::<Score>();
                score = None;
            }
        } else if model.is_empty() || action == 3 {
            let entity = world.spawn((Position(value), Sparkle(value)));
            let expected = Expected {
                position: Some(value),
                sparkle: Some(value),
                ..Expected::default()
            };
            model.push((entity, expected));
        } else {
            let pick = next(model.len());
            let (entity, expected) = &mut model[pick];
            let entity = *entity;
            match action {
                4 => {
                    assert!(world.despawn(entity));
                    model.swap_remove(pick);
                }
                5 => {
                    world.insert(entity, Velocity(value));
                    expected.velocity = Some(value);
                }
                6 => {
                    world.insert(entity, Sparkle(value));
                    expected.sparkle = Some(value);
                }
                7 => {
                    world.remove::<Velocity>(entity);
                    expected.velocity = None;
                }
                8 => {
                    world.remove::<Sparkle>(entity);
                    expected.sparkle = None;
                }
                9 => {
                    world.remove::<Position>(entity);
                    expected.position = None;
                }
                _ => {
                    if let Some(position) = world.get_mut::<Position>(entity) {
                        position.0 = value;
                        expected.position = Some(value);
                    }
                }
            }
        }

        check(&mut world, &model, score);
    }
}

/// Checks that `world` holds exactly the entities of `model`, and the resource `score`.
fn check(world: &mut World, model: &[(Entity, Expected)], score: Option<u32>) {
    assert_eq!(world.len(), model.len());
    assert_eq!(world.resource::<Score>().map(|score| score.0), score);
    for (entity, expected) in model {
        let actual = Expected {
            position: world.get::<Position>(*entity).map(|position| position.0),
            velocity: world.get::<Velocity>(*entity).map(|velocity| velocity.0),
            sparkle: world.get::<Sparkle>(*entity).map(|sparkle| sparkle.0),
        };
        assert_eq!(actual, *expected);
    }
    // The queries see the same entities: each archetype keeps its columns in line.
    let mut visited: Vec<_> = world
        .query::<(Entity, &Position, &Sparkle)>()
        .map(|(entity, position, sparkle)| (entity, position.0, sparkle.0))
        .collect();
    visited.sort_unstable();
    let mut expected: Vec<_> = model
        .iter()
        .filter_map(|(entity, expected)| Some((*entity, expected.position?, expected.sparkle?)))
        .collect();
    expected.sort_unstable();
    assert_eq!(visited, expected);
}
