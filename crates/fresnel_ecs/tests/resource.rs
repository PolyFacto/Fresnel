//! Tests of the resources.

use fresnel_ecs::{Resource, World};

#[derive(Debug, PartialEq)]
struct Time(u64);
impl Resource for Time {}

#[derive(Debug, PartialEq)]
struct Gravity(i32);
impl Resource for Gravity {}

#[test]
fn resources_are_inserted_read_and_written() {
    let mut world = World::new();
    assert_eq!(world.resource::<Time>(), None);

    assert_eq!(world.insert_resource(Time(1)), None);
    assert_eq!(world.insert_resource(Gravity(-10)), None);
    if let Some(time) = world.resource_mut::<Time>() {
        time.0 += 1;
    }

    assert_eq!(world.resource::<Time>(), Some(&Time(2)));
    assert_eq!(world.resource::<Gravity>(), Some(&Gravity(-10)));
}

#[test]
fn inserting_a_resource_replaces_the_old_one() {
    let mut world = World::new();
    world.insert_resource(Time(1));

    assert_eq!(world.insert_resource(Time(2)), Some(Time(1)));
    assert_eq!(world.resource::<Time>(), Some(&Time(2)));
}

#[test]
fn removing_a_resource_returns_it() {
    let mut world = World::new();
    world.insert_resource(Time(1));

    assert_eq!(world.remove_resource::<Time>(), Some(Time(1)));
    assert_eq!(world.remove_resource::<Time>(), None);
    assert_eq!(world.resource_mut::<Time>(), None);
}
