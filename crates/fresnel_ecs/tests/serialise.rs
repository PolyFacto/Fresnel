//! Tests of the serialisation of the state of a world, in the binary and the text formats.

use std::panic::{AssertUnwindSafe, catch_unwind};

use fresnel_ecs::{Component, Entity, Resource, SerialiseMode, TypeRegistry, World};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
struct Position {
    x: f32,
    y: f32,
}
impl Component for Position {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("position");
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
enum Mood {
    Calm,
    Angry { level: u8 },
}
impl Component for Mood {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("mood");
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
struct Target(Entity);
impl Component for Target {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("target");
}

/// Left out of the formats.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Sparkle(i32);
impl Component for Sparkle {}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
struct Time {
    tick: u64,
}
impl Resource for Time {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("time");
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
struct Leader(Entity);
impl Resource for Leader {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("leader");
}

/// Left out of the formats.
struct Frame;
impl Resource for Frame {}

fn types() -> TypeRegistry {
    let mut types = TypeRegistry::new();
    types
        .register_component::<Position>()
        .register_component::<Mood>()
        .register_component::<Target>()
        .register_resource::<Time>()
        .register_resource::<Leader>();
    types
}

/// Writes a world in one format, and reads the result into another world, giving the entities
/// read.
type RoundTrip = fn(&World, &mut World) -> Result<Vec<Entity>, String>;

/// The two formats.
const FORMATS: [(&str, RoundTrip); 2] = [
    ("binary", |src, dst| {
        let bytes = src.to_binary().map_err(|error| error.to_string())?;
        dst.read_binary(&bytes, &types())
            .map_err(|error| error.to_string())
    }),
    ("text", |src, dst| {
        let text = src.to_text().map_err(|error| error.to_string())?;
        dst.read_text(&text, &types())
            .map_err(|error| error.to_string())
    }),
];

/// A small world: three entities that refer to each other, with a gap left by a despawned one.
fn small_world() -> (World, [Entity; 3]) {
    let mut world = World::new();
    let a = world.spawn((Position { x: 1.0, y: 2.0 }, Sparkle(7)));
    let gone = world.spawn(());
    let b = world.spawn((Position { x: 3.0, y: 0.5 }, Mood::Angry { level: 3 }));
    let c = world.spawn(Mood::Calm);
    world.insert(a, Target(b));
    world.insert(c, Target(gone));
    world.despawn(gone);
    world.insert_resource(Time { tick: 42 });
    world.insert_resource(Leader(c));
    world.insert_resource(Frame);
    (world, [a, b, c])
}

#[test]
fn the_text_is_sorted_and_names_each_type() {
    let (world, _) = small_world();
    let expected = r#"(
    resources: {
        "leader": (Some(3)),
        "time": (
            tick: 42,
        ),
    },
    entities: {
        0: {
            "position": (
                x: 1.0,
                y: 2.0,
            ),
            "target": (Some(2)),
        },
        2: {
            "mood": Angry(
                level: 3,
            ),
            "position": (
                x: 3.0,
                y: 0.5,
            ),
        },
        3: {
            "mood": Calm,
            "target": (None),
        },
    },
)"#;
    assert_eq!(world.to_text().unwrap(), expected);
}

#[test]
fn reading_gives_back_the_entities_and_their_components() {
    for (format, copy) in FORMATS {
        let (world, [a, b, c]) = small_world();
        let mut read = World::new();
        let added = copy(&world, &mut read).unwrap();
        assert_eq!(read.len(), 3, "{format}");
        let mut entities: Vec<_> = read.query::<Entity>().collect();
        entities.sort_unstable();
        assert_eq!(added, entities, "{format}: the entities read, by index");
        let [ra, rb, rc] = entities[..] else {
            panic!("{format}: three entities");
        };
        assert_eq!(
            read.get::<Position>(ra),
            world.get::<Position>(a),
            "{format}"
        );
        assert_eq!(
            read.get::<Position>(rb),
            world.get::<Position>(b),
            "{format}"
        );
        assert_eq!(read.get::<Mood>(rb), world.get::<Mood>(b), "{format}");
        assert_eq!(read.get::<Mood>(rc), world.get::<Mood>(c), "{format}");
        assert_eq!(read.get::<Sparkle>(ra), None, "{format}: left out");
        assert_eq!(read.get::<Target>(ra), Some(&Target(rb)), "{format}");
        let dangling = read.get::<Target>(rc).unwrap().0;
        assert!(
            !read.contains(dangling),
            "{format}: the target was despawned"
        );
        assert_eq!(
            read.resource::<Time>(),
            world.resource::<Time>(),
            "{format}"
        );
        assert_eq!(read.resource::<Leader>(), Some(&Leader(rc)), "{format}");
        assert!(read.resource::<Frame>().is_none(), "{format}: left out");
    }
}

#[test]
fn a_dense_world_reads_back_to_the_same_state() {
    for (format, copy) in FORMATS {
        let mut world = World::new();
        let a = world.spawn(Position { x: 0.0, y: 0.0 });
        let b = world.spawn((Mood::Calm, Target(a)));
        world.insert(a, Target(b));
        world.insert_resource(Leader(b));
        let mut read = World::new();
        copy(&world, &mut read).unwrap();
        assert_eq!(
            read.to_text().unwrap(),
            world.to_text().unwrap(),
            "{format}"
        );
        assert!(
            read.contains(a) && read.contains(b),
            "{format}: same handles"
        );
    }
}

#[test]
fn reading_into_a_world_adds_to_it() {
    for (format, copy) in FORMATS {
        let (world, [a, _, _]) = small_world();
        let mut read = World::new();
        let before = read.spawn((Position { x: 9.0, y: 9.0 }, Target(dead_entity())));
        read.insert_resource(Time { tick: 1 });
        let added = copy(&world, &mut read).unwrap();
        assert_eq!(read.len(), 4, "{format}");
        assert_eq!(added.len(), 3, "{format}");
        assert!(
            added
                .iter()
                .all(|&entity| entity != before && read.contains(entity)),
            "{format}: only the entities of the data"
        );
        assert_eq!(
            read.get::<Position>(added[0]),
            world.get::<Position>(a),
            "{format}: in the order of the indices of the data"
        );
        assert_eq!(
            read.get::<Position>(before),
            Some(&Position { x: 9.0, y: 9.0 }),
            "{format}"
        );
        assert_eq!(
            read.resource::<Time>(),
            Some(&Time { tick: 42 }),
            "{format}"
        );
        // Each target names an entity of the data, not one that was there before.
        let targets: Vec<_> = read
            .query::<(Entity, &Target)>()
            .map(|(e, t)| (e, t.0))
            .collect();
        for (entity, target) in targets {
            if entity != before {
                assert_ne!(target, before, "{format}");
            }
        }
    }
}

#[test]
fn a_filtered_text_holds_only_the_entities_kept() {
    let (world, [a, b, c]) = small_world();
    let text = world.to_text_filtered(|entity| entity != b).unwrap();
    let mut read = World::new();
    let added = read.read_text(&text, &types()).unwrap();
    let [ra, rc] = added[..] else {
        panic!("two entities kept, not {}", added.len());
    };
    assert_eq!(read.get::<Position>(ra), world.get::<Position>(a));
    assert_eq!(read.get::<Mood>(rc), world.get::<Mood>(c));
    let target = read.get::<Target>(ra).unwrap().0;
    assert!(
        !read.contains(target),
        "a reference to an entity left out reads as none"
    );
    assert_eq!(
        read.resource::<Leader>(),
        Some(&Leader(rc)),
        "every resource is written"
    );
    assert_eq!(read.resource::<Time>(), world.resource::<Time>());
    assert_eq!(
        world.to_text_filtered(|_| true).unwrap(),
        world.to_text().unwrap(),
        "keeping every entity writes what `to_text` does"
    );
    assert!(world.contains(b), "the world written is left as it was");
}

/// A handle that is no longer alive.
fn dead_entity() -> Entity {
    let mut other = World::new();
    let entity = other.spawn(());
    other.despawn(entity);
    entity
}

#[test]
fn reading_bad_data_fails_and_leaves_the_world_as_it_was() {
    let (world, _) = small_world();
    let text = world.to_text().unwrap();
    let bytes = world.to_binary().unwrap();
    let bad_texts = [
        (
            "an unknown component",
            text.replace("\"mood\"", "\"temper\""),
        ),
        ("an unknown resource", text.replace("\"time\"", "\"clock\"")),
        (
            "a reference to no entity",
            text.replace("Some(2)", "Some(5)"),
        ),
        (
            "a value of the wrong type",
            text.replace("tick: 42", "tick: -1"),
        ),
        ("an entity twice", text.replace("3: {", "2: {")),
        (
            "a mistake of syntax",
            text.replace("},\n    entities", "\n    entities"),
        ),
        ("trailing text", format!("{text} ()")),
    ];
    let mut bad_bytes = vec![
        ("truncated bytes", bytes[..bytes.len() - 1].to_vec()),
        ("trailing bytes", [&bytes[..], &[0]].concat()),
        ("no bytes", Vec::new()),
    ];
    bad_bytes.push(("bytes of a text", text.clone().into_bytes()));

    for (case, text) in bad_texts {
        let mut read = World::new();
        let kept = read.spawn(Position { x: 5.0, y: 5.0 });
        let result = read.read_text(&text, &types());
        assert!(result.is_err(), "{case}");
        assert_eq!(read.len(), 1, "{case}");
        assert!(read.contains(kept), "{case}");
        assert!(read.resource::<Time>().is_none(), "{case}");
    }
    for (case, bytes) in bad_bytes {
        let mut read = World::new();
        let result = read.read_binary(&bytes, &types());
        assert!(result.is_err(), "{case}");
        assert!(read.is_empty(), "{case}");
    }
}

#[test]
fn a_text_error_says_where_it_is() {
    let mut world = World::new();
    let error = world
        .read_text(
            "(\n    entities: {\n        0: { \"temper\": 1 },\n    },\n)",
            &types(),
        )
        .unwrap_err();
    let message = error.to_string();
    assert!(message.starts_with("3:"), "{message}");
    assert!(message.contains("temper"), "{message}");
}

#[test]
fn a_type_missing_from_the_registry_fails() {
    let (world, _) = small_world();
    let mut types = TypeRegistry::new();
    types.register_component::<Position>();
    let mut read = World::new();
    assert!(
        read.read_binary(&world.to_binary().unwrap(), &types)
            .is_err()
    );
    assert!(read.read_text(&world.to_text().unwrap(), &types).is_err());
    assert!(read.is_empty());
}

#[test]
fn an_entity_is_only_serialised_as_part_of_a_world() {
    let mut world = World::new();
    let entity = world.spawn(());
    assert!(ron::to_string(&entity).is_err());
    assert!(ron::from_str::<Entity>("Some(0)").is_err());
}

#[test]
#[should_panic(expected = "it is not serialised")]
fn registering_a_type_left_out_panics() {
    TypeRegistry::new().register_component::<Sparkle>();
}

#[derive(Serialize, Deserialize)]
struct OtherPosition;
impl Component for OtherPosition {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("position");
}

#[test]
#[should_panic(expected = "two types are registered under the name `position`")]
fn registering_two_types_under_one_name_panics() {
    TypeRegistry::new()
        .register_component::<Position>()
        .register_component::<OtherPosition>();
}

#[test]
#[should_panic(expected = "are both serialised as `position`")]
fn a_world_with_two_types_under_one_name_panics() {
    let mut world = World::new();
    world.spawn(Position { x: 0.0, y: 0.0 });
    world.spawn(OtherPosition);
}

#[test]
fn registering_a_type_twice_is_harmless() {
    let mut types = types();
    types.register_component::<Position>();
    let (world, _) = small_world();
    World::new()
        .read_binary(&world.to_binary().unwrap(), &types)
        .unwrap();
}

/// A component whose reading panics.
#[derive(Serialize)]
struct Fragile;
impl<'de> Deserialize<'de> for Fragile {
    fn deserialize<D: serde::Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
        panic!("the value breaks");
    }
}
impl Component for Fragile {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("fragile");
}

#[test]
fn a_panicking_read_leaves_the_world_as_it_was_and_reading_works_again() {
    let mut world = World::new();
    world.spawn((Position { x: 1.0, y: 1.0 }, Fragile));
    let bytes = world.to_binary().unwrap();
    let mut types = types();
    types.register_component::<Fragile>();
    let mut read = World::new();
    let result = catch_unwind(AssertUnwindSafe(|| read.read_binary(&bytes, &types)));
    assert!(result.is_err());
    assert!(read.is_empty());
    let (world, _) = small_world();
    read.read_text(&world.to_text().unwrap(), &types).unwrap();
    assert_eq!(read.len(), 3);
}

/// The number of random changes, fewer under Miri, which is much slower.
const RANDOM_STEPS: i32 = if cfg!(miri) { 60 } else { 1500 };

/// How often the random test writes and reads the world, in steps.
const ROUND_TRIP_EVERY: i32 = if cfg!(miri) { 20 } else { 50 };

/// What the test expects of one entity: its serialised components.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Expected {
    position: Option<f32>,
    mood: Option<u8>,
    target: Option<Aim>,
}

/// What a target names.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Aim {
    /// An entity of the model.
    At(Entity),
    /// An entity despawned since.
    Gone,
}

/// Changes a world at random, and checks after many steps that both formats read back the
/// entities of a plain model, in the order of their indices, with their references.
#[test]
fn random_worlds_read_back_to_a_model() {
    let mut world = World::new();
    let mut model: Vec<(Entity, Expected)> = Vec::new();
    // A linear congruential generator: the test needs no quality, only a fixed sequence.
    let mut state: u64 = 98765;
    let mut next = |bound: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).unwrap() % bound
    };

    for step in 1..=RANDOM_STEPS {
        let value = u8::try_from(step % 256).unwrap();
        let action = next(8);
        if model.is_empty() || action == 0 {
            let position = f32::from(value);
            let entity = world.spawn((
                Position {
                    x: position,
                    y: 0.0,
                },
                Sparkle(1),
            ));
            let expected = Expected {
                position: Some(position),
                ..Expected::default()
            };
            model.push((entity, expected));
        } else {
            let pick = next(model.len());
            let entity = model[pick].0;
            let expected = &mut model[pick].1;
            match action {
                1 => {
                    assert!(world.despawn(entity));
                    model.swap_remove(pick);
                    for (_, expected) in &mut model {
                        if expected.target == Some(Aim::At(entity)) {
                            expected.target = Some(Aim::Gone);
                        }
                    }
                }
                2 => {
                    world.insert(entity, Mood::Angry { level: value });
                    expected.mood = Some(value);
                }
                3 => {
                    world.remove::<Mood>(entity);
                    expected.mood = None;
                }
                4 => {
                    let target = model[next(model.len())].0;
                    world.insert(entity, Target(target));
                    model[pick].1.target = Some(Aim::At(target));
                }
                5 => {
                    world.remove::<Target>(entity);
                    expected.target = None;
                }
                6 => {
                    world.remove::<Position>(entity);
                    expected.position = None;
                }
                _ => {
                    world.remove::<Sparkle>(entity);
                }
            }
        }

        if step % ROUND_TRIP_EVERY == 0 {
            for (format, copy) in FORMATS {
                let mut read = World::new();
                copy(&world, &mut read).unwrap();
                check(&mut read, &model, format);
            }
        }
    }
}

/// Checks that `read` holds the entities of `model`, in the order of their indices, with their
/// serialised components only, and targets that name the same entities.
fn check(read: &mut World, model: &[(Entity, Expected)], format: &str) {
    let mut model = model.to_vec();
    model.sort_unstable_by_key(|(entity, _)| entity.index());
    let mut entities: Vec<_> = read.query::<Entity>().collect();
    entities.sort_unstable();
    assert_eq!(entities.len(), model.len(), "{format}");
    for (&entity, (_, expected)) in entities.iter().zip(&model) {
        let actual = Expected {
            position: read.get::<Position>(entity).map(|position| position.x),
            mood: read.get::<Mood>(entity).map(|mood| match mood {
                Mood::Calm => 0,
                Mood::Angry { level } => *level,
            }),
            target: read.get::<Target>(entity).map(|target| {
                let position = entities.iter().position(|&other| other == target.0);
                assert_eq!(position.is_some(), read.contains(target.0), "{format}");
                position.map_or(Aim::Gone, |position| Aim::At(model[position].0))
            }),
        };
        assert_eq!(actual, *expected, "{format}");
        assert!(read.get::<Sparkle>(entity).is_none(), "{format}: left out");
    }
}

/// A component that takes no byte in the binary format.
#[derive(Serialize, Deserialize)]
struct Frozen;
impl Component for Frozen {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("frozen");
}

#[test]
fn a_column_longer_than_its_entities_fails_before_it_is_read() {
    let mut world = World::new();
    world.spawn(Frozen);
    let mut bytes = world.to_binary().unwrap();
    // The last byte is the length of the column of `Frozen`, 1: claim 2^32 - 1 values instead,
    // which would take minutes to read for a type that takes no byte.
    assert_eq!(bytes.pop(), Some(1));
    bytes.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
    let mut types = TypeRegistry::new();
    types.register_component::<Frozen>();
    let mut read = World::new();
    let error = read.read_binary(&bytes, &types).unwrap_err();
    assert!(error.to_string().contains("frozen"), "{error}");
    assert!(read.is_empty());
}

/// A resource serialised under the name of `Time`.
#[derive(Serialize, Deserialize)]
struct Clock;
impl Resource for Clock {
    const SERIALISE: SerialiseMode<Self> = SerialiseMode::serde("time");
}

#[test]
fn a_resource_named_as_another_of_the_world_panics_and_leaves_the_world_as_it_was() {
    let (world, _) = small_world();
    let bytes = world.to_binary().unwrap();
    let mut read = World::new();
    read.insert_resource(Clock);
    let result = catch_unwind(AssertUnwindSafe(|| read.read_binary(&bytes, &types())));
    assert!(result.is_err());
    assert!(read.is_empty());
    assert!(read.resource::<Clock>().is_some());
    assert!(read.resource::<Leader>().is_none());
}
