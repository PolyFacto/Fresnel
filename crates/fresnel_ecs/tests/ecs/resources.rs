//! Resources: stored in the world, read and written by systems.

use fresnel_ecs::{Res, ResMut, Resource, Schedule, World};

use crate::common::pool;

/// A resource holding a value.
#[derive(Debug, PartialEq, Eq)]
struct Score(u32);
impl Resource for Score {}

/// A second resource type.
#[derive(Debug, PartialEq, Eq)]
struct Multiplier(u32);
impl Resource for Multiplier {}

#[test]
fn a_world_holds_one_resource_per_type() {
    let mut world = World::new();
    assert_eq!(world.resource::<Score>(), None);
    assert_eq!(world.insert_resource(Score(1)), None);
    assert_eq!(world.insert_resource(Score(2)), Some(Score(1)));
    world.insert_resource(Multiplier(3));
    world.resource_mut::<Score>().expect("inserted").0 += 10;
    assert_eq!(world.resource::<Score>(), Some(&Score(12)));
    assert_eq!(world.remove_resource::<Score>(), Some(Score(12)));
    assert_eq!(world.remove_resource::<Score>(), None);
    assert_eq!(world.resource_mut::<Score>(), None);
    assert_eq!(world.resource::<Multiplier>(), Some(&Multiplier(3)));
}

#[test]
fn systems_read_and_write_resources() {
    let mut world = World::new();
    world.insert_resource(Score(1));
    world.insert_resource(Multiplier(3));
    let mut schedule = Schedule::new();
    let stage = schedule.add_stage("test.stage");
    schedule.add_system(
        &mut world,
        stage,
        "test.multiply",
        |mut score: ResMut<Score>, multiplier: Res<Multiplier>| score.0 *= multiplier.0,
    );
    let jobs = pool(2);
    for _ in 0..3 {
        schedule
            .run(&mut world, &jobs)
            .expect("the world holds both resources");
    }
    assert_eq!(world.resource::<Score>(), Some(&Score(27)));
}
