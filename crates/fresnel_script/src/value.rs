//! Values scripts and the engine exchange: the fields of components and of events, as Luau sees them.

use fresnel_assets::VirtualPath;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, World};

/// A value scripts and the engine exchange: a field of a component, of an event, an argument.
///
/// Only plain values: no Luau table or function crosses to the engine, so that what a script sends can be
/// stored, compared, replayed, and later sent over the network (ADR 0012).
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptValue {
    /// Luau's `nil`: no value.
    Nil,
    /// `true` or `false`.
    Boolean(bool),
    /// A number, a `f64` as in Luau.
    Number(f64),
    /// A text.
    String(String),
    /// A Luau `vector`: three `f32`, a point or a direction in meters, a color.
    Vector(Vec3),
    /// An entity, which scripts see as a number ([`entity_number`]).
    Entity(Entity),
    /// A list of values, a Luau array: `{ "torch", "lit" }`.
    List(Vec<ScriptValue>),
}

impl ScriptValue {
    /// What the value is, as an error message names it: `number`, `vector`.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Nil => "nil",
            Self::Boolean(_) => "boolean",
            Self::Number(_) => "number",
            Self::String(_) => "string",
            Self::Vector(_) => "vector",
            Self::Entity(_) => "entity",
            Self::List(_) => "list",
        }
    }

    /// The entity this value names, an [`Entity`] or the number scripts see it as, if it is alive in `world`.
    #[must_use]
    pub fn entity(&self, world: &World) -> Option<Entity> {
        match *self {
            Self::Entity(entity) => world.is_alive(entity).then_some(entity),
            Self::Number(number) => entity_from_number(number, world),
            _ => None,
        }
    }
}

/// A Rust type a component's field, a method's argument or an event's field can have, and how it converts to
/// and from what scripts see.
pub trait ScriptType: Sized {
    /// Its type in Luau, as the type definitions write it: `number`, `vector`, `Entity`.
    const LUAU_TYPE: &'static str;

    /// The value scripts see.
    fn to_script(&self) -> ScriptValue;

    /// The value a script gave, or `None` if it is not of this type. Entities are looked up in `world`.
    fn from_script(value: &ScriptValue, world: &World) -> Option<Self>;
}

impl ScriptType for f32 {
    const LUAU_TYPE: &'static str = "number";

    fn to_script(&self) -> ScriptValue {
        ScriptValue::Number(f64::from(*self))
    }

    fn from_script(value: &ScriptValue, _: &World) -> Option<Self> {
        match *value {
            // Rounded to the nearest `f32`, the same way on every machine.
            ScriptValue::Number(number) => Some(number as f32),
            _ => None,
        }
    }
}

impl ScriptType for i32 {
    const LUAU_TYPE: &'static str = "number";

    fn to_script(&self) -> ScriptValue {
        ScriptValue::Number(f64::from(*self))
    }

    fn from_script(value: &ScriptValue, _: &World) -> Option<Self> {
        match *value {
            // Whole numbers within range only: a script giving 1.5 made a mistake.
            ScriptValue::Number(number)
                if number.fract() == 0.0
                    && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&number) =>
            {
                Some(number as i32)
            }
            _ => None,
        }
    }
}

impl ScriptType for bool {
    const LUAU_TYPE: &'static str = "boolean";

    fn to_script(&self) -> ScriptValue {
        ScriptValue::Boolean(*self)
    }

    fn from_script(value: &ScriptValue, _: &World) -> Option<Self> {
        match *value {
            ScriptValue::Boolean(boolean) => Some(boolean),
            _ => None,
        }
    }
}

impl ScriptType for Vec3 {
    const LUAU_TYPE: &'static str = "vector";

    fn to_script(&self) -> ScriptValue {
        ScriptValue::Vector(*self)
    }

    fn from_script(value: &ScriptValue, _: &World) -> Option<Self> {
        match *value {
            ScriptValue::Vector(vector) => Some(vector),
            _ => None,
        }
    }
}

impl ScriptType for String {
    const LUAU_TYPE: &'static str = "string";

    fn to_script(&self) -> ScriptValue {
        ScriptValue::String(self.clone())
    }

    fn from_script(value: &ScriptValue, _: &World) -> Option<Self> {
        match value {
            ScriptValue::String(text) => Some(text.clone()),
            _ => None,
        }
    }
}

impl ScriptType for VirtualPath {
    const LUAU_TYPE: &'static str = "string";

    fn to_script(&self) -> ScriptValue {
        ScriptValue::String(self.to_string())
    }

    fn from_script(value: &ScriptValue, _: &World) -> Option<Self> {
        match value {
            ScriptValue::String(text) => VirtualPath::new(text.as_str()).ok(),
            _ => None,
        }
    }
}

impl ScriptType for Entity {
    const LUAU_TYPE: &'static str = "Entity";

    fn to_script(&self) -> ScriptValue {
        ScriptValue::Entity(*self)
    }

    fn from_script(value: &ScriptValue, world: &World) -> Option<Self> {
        value.entity(world)
    }
}

impl ScriptType for Vec<String> {
    const LUAU_TYPE: &'static str = "{string}";

    fn to_script(&self) -> ScriptValue {
        ScriptValue::List(self.iter().map(String::to_script).collect())
    }

    fn from_script(value: &ScriptValue, world: &World) -> Option<Self> {
        match value {
            ScriptValue::List(values) => values
                .iter()
                .map(|value| String::from_script(value, world))
                .collect(),
            _ => None,
        }
    }
}

/// Bits of an entity's generation a script's number for it keeps: with its 32 bits of index, the number stays a
/// whole number a `f64` holds exactly (53 bits).
const GENERATION_BITS: u32 = 21;
/// The kept bits of a generation.
const GENERATION_MASK: u32 = (1 << GENERATION_BITS) - 1;
/// 2³², the weight of the generation's bits in the number.
const INDEX_RANGE: f64 = 4_294_967_296.0;

/// The number scripts see `entity` as: its index, plus the low 21 bits of its generation times 2³².
///
/// A number is a whole `f64`: equal entities give equal numbers, so that scripts compare them and key tables by
/// them, and iterating such a table gives the same order on every machine. A stale number is recognized unless
/// its slot was reused a multiple of 2²¹ times since: two million despawns in one slot while a script holds it.
#[must_use]
pub fn entity_number(entity: Entity) -> f64 {
    f64::from(entity.index()) + f64::from(entity.generation() & GENERATION_MASK) * INDEX_RANGE
}

/// The live entity of `world` that `number` stands for ([`entity_number`]), if any.
#[must_use]
pub fn entity_from_number(number: f64, world: &World) -> Option<Entity> {
    if !(0.0..INDEX_RANGE * f64::from(GENERATION_MASK + 1)).contains(&number)
        || number.fract() != 0.0
    {
        return None;
    }
    // Whole, and within 53 bits, from the check above.
    let bits = number as u64;
    let index = (bits % (1 << u32::BITS)) as u32;
    let generation = (bits >> u32::BITS) as u32;
    world
        .entity_at(index)
        .filter(|entity| entity.generation() & GENERATION_MASK == generation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entity_number_finds_its_entity_while_it_lives() {
        let mut world = World::new();
        let first = world.spawn(());
        let number = entity_number(first);
        assert_eq!(entity_from_number(number, &world), Some(first));
        world.despawn(first).expect("alive");
        let reused = world.spawn(());
        assert_eq!(reused.index(), first.index(), "the slot is reused");
        assert_eq!(entity_from_number(number, &world), None, "stale");
        assert_eq!(
            entity_from_number(entity_number(reused), &world),
            Some(reused)
        );
    }

    #[test]
    fn whole_numbers_within_range_are_integers() {
        let world = World::new();
        assert_eq!(i32::from_script(&3_i32.to_script(), &world), Some(3));
        assert_eq!(
            i32::from_script(&ScriptValue::Number(-7.0), &world),
            Some(-7)
        );
        for wrong in [1.5, f64::NAN, f64::INFINITY, 1.0e12] {
            assert_eq!(
                i32::from_script(&ScriptValue::Number(wrong), &world),
                None,
                "{wrong}"
            );
        }
    }

    #[test]
    fn numbers_that_name_no_entity_are_refused() {
        let mut world = World::new();
        let entity = world.spawn(());
        let number = entity_number(entity);
        for wrong in [number + 0.5, -number, f64::NAN, f64::INFINITY, 1.0e300] {
            assert_eq!(entity_from_number(wrong, &world), None, "{wrong}");
        }
    }

    #[test]
    fn values_convert_to_their_types_only() {
        let world = World::new();
        assert_eq!(
            f32::from_script(&ScriptValue::Number(0.5), &world),
            Some(0.5)
        );
        assert_eq!(f32::from_script(&ScriptValue::Boolean(true), &world), None);
        let tags = vec!["torch".to_owned(), "lit".to_owned()];
        assert_eq!(
            Vec::<String>::from_script(&tags.to_script(), &world),
            Some(tags)
        );
        assert_eq!(
            VirtualPath::from_script(&ScriptValue::String("../escape".to_owned()), &world),
            None,
            "a path breaking the rules"
        );
    }
}
