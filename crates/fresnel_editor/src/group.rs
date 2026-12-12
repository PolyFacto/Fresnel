//! Entities placed together: a prefab's, or those copied or duplicated (ADR 0069). Their positions are kept
//! relative to the group's origin, the point placed on the ground; placing the group moves it there, turned by
//! quarter turns: positions turn around the origin, and pieces of the static world turn with them (their `Turn`,
//! their trigger zones).

use fresnel_app::{Position, Turn};
use fresnel_assets::{EntityValues, Number, SceneComponent, SceneRegistry, SceneValue, ValueStep};
use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, World};
use fresnel_physics::Trigger;

use crate::history::Components;

/// The number of a group's first entity in a prefab's file.
const FIRST_NUMBER: u32 = 1;
/// Quarter turns in a whole turn.
const QUARTERS: u8 = 4;
/// Where a trigger zone's size along X lies in its saved form; along Y, the next element.
const TRIGGER_SIZE_X: [ValueStep; 2] = [ValueStep::Field("size_m"), ValueStep::Element(0)];
const TRIGGER_SIZE_Y: [ValueStep; 2] = [ValueStep::Field("size_m"), ValueStep::Element(1)];

/// Entities to place together, their positions relative to the group's origin.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Group {
    entities: Vec<Components>,
    /// Where the origin stood when the entities were taken from a scene: where a duplicate goes at first.
    origin: Option<Vec3>,
}

impl Group {
    /// The group of a prefab's entities, or of copied entities as text: their positions relative already.
    pub(crate) fn from_values(entities: Vec<EntityValues>) -> Self {
        Self {
            entities: entities
                .into_iter()
                .map(|entity| entity.components)
                .collect(),
            origin: None,
        }
    }

    /// The group of `entities` of `world`, in that order, their components read through `registry`: its origin
    /// is the position of the first that has one.
    ///
    /// # Errors
    ///
    /// Why a component cannot be read: one holding an asset made in code.
    pub(crate) fn of_entities(
        world: &World,
        registry: &SceneRegistry,
        entities: &[Entity],
    ) -> Result<Self, String> {
        let mut read: Vec<Components> = entities
            .iter()
            .map(|&entity| {
                registry
                    .values_of(world, entity)
                    .map_err(|(name, problem)| format!("cannot copy `{name}`: {problem}"))
            })
            .collect::<Result<_, _>>()?;
        let origin = read.iter().find_map(|components| position_of(components));
        if let Some(origin) = origin {
            for components in &mut read {
                move_by(components, -origin);
            }
        }
        Ok(Self {
            entities: read,
            origin,
        })
    }

    /// How many entities the group holds.
    pub(crate) fn len(&self) -> usize {
        self.entities.len()
    }

    /// Where the origin stood when the entities were taken from a scene.
    pub(crate) fn origin(&self) -> Option<Vec3> {
        self.origin
    }

    /// The components of the group's entity `index` once the group is placed with its origin at `at`, turned by
    /// `turn` quarter turns counterclockwise seen from above.
    pub(crate) fn placed(&self, index: usize, at: Vec3, turn: u8) -> Components {
        let mut components = self.entities[index].clone();
        let turn = turn % QUARTERS;
        for (name, value) in &mut components {
            match *name {
                Position::NAME => {
                    if let Some(point) = point_of(value) {
                        set_point(value, at + Turn::new(turn).apply(point));
                    }
                }
                Turn::NAME => {
                    if let SceneValue::Number(number) = value {
                        let quarters = number.as_f64() + f64::from(turn);
                        *number = number.with_f64(quarters % f64::from(QUARTERS));
                    }
                }
                Trigger::NAME if turn % 2 == 1 => swap(value, &TRIGGER_SIZE_X, &TRIGGER_SIZE_Y),
                _ => {}
            }
        }
        components
    }

    /// Every entity of the group placed with its origin at `at`, turned by `turn` quarter turns.
    pub(crate) fn all_placed(&self, at: Vec3, turn: u8) -> impl Iterator<Item = Components> + '_ {
        (0..self.len()).map(move |index| self.placed(index, at, turn))
    }

    /// The group's entities as a prefab's file holds them: numbered from 1, positions relative to the origin.
    pub(crate) fn to_values(&self) -> Vec<EntityValues> {
        (FIRST_NUMBER..)
            .zip(&self.entities)
            .map(|(number, components)| EntityValues {
                number,
                components: components.clone(),
            })
            .collect()
    }
}

/// The position among `components`, if any.
pub(crate) fn position_of(components: &[(&'static str, SceneValue)]) -> Option<Vec3> {
    components
        .iter()
        .find(|(name, _)| *name == Position::NAME)
        .and_then(|(_, value)| point_of(value))
}

/// Moves the position among `components`, if any, by `offset`.
fn move_by(components: &mut Components, offset: Vec3) {
    for (name, value) in components {
        if *name == Position::NAME
            && let Some(point) = point_of(value)
        {
            set_point(value, point + offset);
        }
    }
}

/// The point a position's saved form holds: `(x, y, z)`.
pub(crate) fn point_of(value: &SceneValue) -> Option<Vec3> {
    let coordinate = |axis: usize| match value.at(&[ValueStep::Element(axis)]) {
        // Positions are `f32`: their saved form's numbers too.
        Some(SceneValue::Number(number)) => Some(number.as_f64() as f32),
        _ => None,
    };
    Some(Vec3::new(coordinate(0)?, coordinate(1)?, coordinate(2)?))
}

/// Sets the point of a position's saved form, `value`, to `point`.
pub(crate) fn set_point(value: &mut SceneValue, point: Vec3) {
    for (axis, coordinate) in point.to_array().into_iter().enumerate() {
        if let Some(SceneValue::Number(number)) = value.at_mut(&[ValueStep::Element(axis)]) {
            *number = number.with_f64(f64::from(coordinate));
        }
    }
}

/// Swaps the values at `first` and `second` in `value`, when both are numbers.
fn swap(value: &mut SceneValue, first: &[ValueStep], second: &[ValueStep]) {
    let numbers = |value: &SceneValue, path| match value.at(path) {
        Some(SceneValue::Number(number)) => Some(*number),
        _ => None,
    };
    let (Some(a), Some(b)) = (numbers(value, first), numbers(value, second)) else {
        return;
    };
    let mut set = |path, number: Number| {
        if let Some(target) = value.at_mut(path) {
            *target = SceneValue::Number(number);
        }
    };
    set(first, b);
    set(second, a);
}

#[cfg(test)]
mod tests {
    use fresnel_app::Position;
    use fresnel_physics::Trigger;

    use super::*;

    /// Largest rounding error accepted on positions, in meters.
    const TOLERANCE: f32 = 1e-5;

    fn registry() -> SceneRegistry {
        let mut registry = SceneRegistry::new();
        registry
            .register::<Position>()
            .register::<Turn>()
            .register::<Trigger>();
        registry
    }

    /// A lantern: a post turned once at `at`, and its light's zone above it, wider along X.
    fn lantern(world: &mut World, at: Vec3) -> [Entity; 2] {
        [
            world.spawn((Position::new(at), Turn::new(1))),
            world.spawn((
                Position::new(at + Vec3::new(0.0, 0.0, 0.5)),
                Trigger::new(Vec3::new(2.0, 1.0, 0.4)),
            )),
        ]
    }

    fn assert_near(actual: Option<Vec3>, expected: Vec3) {
        let actual = actual.expect("a position");
        assert!(
            actual.distance(expected) < TOLERANCE,
            "{actual} is not {expected}"
        );
    }

    fn value<'a>(components: &'a Components, name: &str) -> &'a SceneValue {
        &components
            .iter()
            .find(|(component, _)| *component == name)
            .expect("held")
            .1
    }

    #[test]
    fn entities_copied_keep_their_places_around_the_first() {
        let registry = registry();
        let mut world = World::new();
        let entities = lantern(&mut world, Vec3::new(3.0, 4.0, 0.1));
        let group = Group::of_entities(&world, &registry, &entities).expect("copied");
        assert_eq!(group.origin(), Some(Vec3::new(3.0, 4.0, 0.1)));
        assert_near(position_of(&group.entities[0]), Vec3::ZERO);
        assert_near(position_of(&group.entities[1]), Vec3::new(0.0, 0.0, 0.5));
        let values = group.to_values();
        assert_eq!(values[1].number, 2);
        assert_eq!(Group::from_values(values).entities, group.entities);
    }

    #[test]
    fn a_group_placed_turned_turns_its_pieces_and_their_zones() {
        let registry = registry();
        let mut world = World::new();
        let entities = [
            world.spawn((Position::new(Vec3::ZERO), Turn::new(3))),
            world.spawn((
                Position::new(Vec3::new(1.0, 0.0, 0.5)),
                Trigger::new(Vec3::new(2.0, 1.0, 0.4)),
            )),
        ];
        let group = Group::of_entities(&world, &registry, &entities).expect("copied");
        let at = Vec3::new(5.0, 5.0, 0.2);
        let piece = group.placed(0, at, 1);
        assert_near(position_of(&piece), at);
        assert_eq!(
            value(&piece, Turn::NAME),
            &SceneValue::Number(Number::U8(0)),
            "3 and 1 make a whole turn"
        );
        let zone = group.placed(1, at, 1);
        assert_near(position_of(&zone), at + Vec3::new(0.0, 1.0, 0.5));
        let size = |axis| {
            value(&zone, Trigger::NAME).at(&[ValueStep::Field("size_m"), ValueStep::Element(axis)])
        };
        assert_eq!(size(0), Some(&SceneValue::Number(Number::F32(1.0))));
        assert_eq!(size(1), Some(&SceneValue::Number(Number::F32(2.0))));
        let straight = group.placed(1, at, 2);
        assert_near(position_of(&straight), at + Vec3::new(-1.0, 0.0, 0.5));
        assert_eq!(group.all_placed(at, 0).count(), 2);
    }
}
