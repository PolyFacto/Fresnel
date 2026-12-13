//! Components scripts read and write: what each exposes, described once in Rust.

use std::any::TypeId;
use std::fmt::Write as _;

use fresnel_assets::{Asset, Assets, Handle, VirtualPath, load_asset};
use fresnel_ecs::{Component, Entity, QueryState, With, World};

use crate::value::{ScriptType, ScriptValue};

/// A component scripts can read and write, through a global named after it: `PointLight[torch].intensity_lm`.
///
/// A component exposes either a **value** (`Position[ball]` is a `vector`) or **fields** (`PointLight[torch]` is
/// a view whose fields read and write the component in place), and **methods**, called as
/// `Ball.shoot(ball, velocity_change)`. The engine's crates expose their own components; a game exposes its own
/// by implementing this trait and [registering](crate::register_component) them.
///
/// ```
/// use fresnel_ecs::Component;
/// use fresnel_script::{ComponentDescription, ScriptComponent};
///
/// #[derive(Default)]
/// struct Torch { lit: bool, flicker: f32 }
/// impl Component for Torch {}
///
/// impl ScriptComponent for Torch {
///     const NAME: &'static str = "Torch";
///
///     fn describe(description: &mut ComponentDescription<Self>) {
///         description
///             .field("lit", |torch| torch.lit, |torch, lit| torch.lit = lit)
///             .field("flicker", |torch| torch.flicker, |torch, flicker| torch.flicker = flicker)
///             .constructed_by(Torch::default);
///     }
/// }
/// ```
pub trait ScriptComponent: Component + Sized {
    /// The component's name in scripts: the global they reach it through. The same as its name in scene files,
    /// when it has one.
    const NAME: &'static str;

    /// Says what scripts see of the component.
    fn describe(description: &mut ComponentDescription<Self>);
}

/// Reads one entity's component, converted for scripts.
type Getter = Box<dyn Fn(&World, Entity) -> Option<ScriptValue> + Send + Sync>;
/// Writes one entity's component from what a script gave, or says why it cannot.
type Setter = Box<dyn Fn(&mut World, Entity, &ScriptValue) -> Result<(), String> + Send + Sync>;

/// What scripts see of a component `C`, as [`ScriptComponent::describe`] says it.
pub struct ComponentDescription<C> {
    value: Option<Value>,
    fields: Vec<Field>,
    methods: Vec<Method>,
    construct: Option<fn() -> C>,
}

/// A component's value, for components that are one value ([`ComponentDescription::value`]).
pub(crate) struct Value {
    pub(crate) luau_type: &'static str,
    pub(crate) get: Getter,
    /// Sets it, adding the component if the entity lacks it.
    pub(crate) set: Setter,
}

/// A field of a component's view.
pub(crate) struct Field {
    pub(crate) name: &'static str,
    pub(crate) luau_type: &'static str,
    /// Whether it may be `nil`.
    pub(crate) is_optional: bool,
    pub(crate) get: Getter,
    /// `None` for a field scripts only read.
    pub(crate) set: Option<Setter>,
}

/// A function scripts call on an entity's component: `Ball.shoot(ball, velocity_change)`.
pub(crate) struct Method {
    pub(crate) name: &'static str,
    pub(crate) argument_type: &'static str,
    pub(crate) call: Setter,
}

impl<C: ScriptComponent> ComponentDescription<C> {
    fn new() -> Self {
        Self {
            value: None,
            fields: Vec::new(),
            methods: Vec::new(),
            construct: None,
        }
    }

    /// The component is one value, of type `T`: `Position[ball]` reads it through `get`, `Position[ball] = p`
    /// writes it through `set`, or adds the component made by `new` if the entity lacks it.
    pub fn value<T: ScriptType + 'static>(
        &mut self,
        get: fn(&C) -> T,
        set: fn(&mut C, T),
        new: fn(T) -> C,
    ) -> &mut Self {
        self.value = Some(Value {
            luau_type: T::LUAU_TYPE,
            get: getter(get),
            set: Box::new(move |world, entity, value| {
                let value = convert::<T>(value, world)?;
                match world.get_mut::<C>(entity) {
                    Some(component) => set(component, value),
                    None => insert(world, entity, new(value))?,
                }
                Ok(())
            }),
        });
        self
    }

    /// A field of the component's view, named `name`, of type `T`, read through `get` and written through
    /// `set`: `PointLight[torch].intensity_lm = 800`.
    pub fn field<T: ScriptType + 'static>(
        &mut self,
        name: &'static str,
        get: fn(&C) -> T,
        set: fn(&mut C, T),
    ) -> &mut Self {
        self.fields.push(Field {
            name,
            luau_type: T::LUAU_TYPE,
            is_optional: false,
            get: getter(get),
            set: Some(Box::new(move |world, entity, value| {
                let value = convert::<T>(value, world)?;
                set(component_mut::<C>(world, entity)?, value);
                Ok(())
            })),
        });
        self
    }

    /// A field only some of the component's values have, such as a shape's radius, which a box lacks: `get` gives
    /// `None`, which scripts read as `nil`, where it is missing, and `set` the error a script writing it there gets.
    pub fn optional_field<T: ScriptType + 'static>(
        &mut self,
        name: &'static str,
        get: fn(&C) -> Option<T>,
        set: fn(&mut C, T) -> Result<(), String>,
    ) -> &mut Self {
        self.fields.push(Field {
            name,
            luau_type: T::LUAU_TYPE,
            is_optional: true,
            get: optional_getter(get),
            set: Some(Box::new(move |world, entity, value| {
                let value = convert::<T>(value, world)?;
                set(component_mut::<C>(world, entity)?, value)
            })),
        });
        self
    }

    /// A field the component may leave unset, such as a value a volume does not name: `get` gives `None`, which
    /// scripts read as `nil`, and a script writing `nil` unsets it through `set`:
    /// `PostProcess[flash].saturation = nil`.
    pub fn field_or_nil<T: ScriptType + 'static>(
        &mut self,
        name: &'static str,
        get: fn(&C) -> Option<T>,
        set: fn(&mut C, Option<T>),
    ) -> &mut Self {
        self.fields.push(Field {
            name,
            luau_type: T::LUAU_TYPE,
            is_optional: true,
            get: optional_getter(get),
            set: Some(Box::new(move |world, entity, value| {
                let value = match value {
                    ScriptValue::Nil => None,
                    value => Some(convert::<T>(value, world)?),
                };
                set(component_mut::<C>(world, entity)?, value);
                Ok(())
            })),
        });
        self
    }

    /// A field scripts read but never write: `Ball[ball].velocity`.
    pub fn read_only<T: ScriptType + 'static>(
        &mut self,
        name: &'static str,
        get: fn(&C) -> T,
    ) -> &mut Self {
        self.fields.push(Field {
            name,
            luau_type: T::LUAU_TYPE,
            is_optional: false,
            get: getter(get),
            set: None,
        });
        self
    }

    /// A field scripts read but never write, read through `get` with the world, and `nil` when `get` gives
    /// `None`: what the world holds for an id the component keeps, such as the name of the surface a ball rolls
    /// on (`Ball[ball].ground`).
    pub fn read_only_in_world<T: ScriptType + 'static>(
        &mut self,
        name: &'static str,
        get: fn(&C, &World) -> Option<T>,
    ) -> &mut Self {
        self.fields.push(Field {
            name,
            luau_type: T::LUAU_TYPE,
            is_optional: true,
            get: Box::new(move |world, entity| {
                world.get::<C>(entity).map(|component| {
                    get(component, world).map_or(ScriptValue::Nil, |value| value.to_script())
                })
            }),
            set: None,
        });
        self
    }

    /// A field naming an asset of type `A` by the path of its file, read through `get` and written through `set`:
    /// `Decal[scorch].sprite = "sprites/scorch/sprite.ron"`. Writing a path loads its asset from the world's files
    /// if it is not loaded yet; reading gives the path it was loaded from, `nil` for an asset made in code.
    pub fn asset_field<A: Asset>(
        &mut self,
        name: &'static str,
        get: fn(&C) -> Handle<A>,
        set: fn(&mut C, Handle<A>),
    ) -> &mut Self {
        self.fields.push(Field {
            name,
            luau_type: VirtualPath::LUAU_TYPE,
            is_optional: true,
            get: Box::new(move |world, entity| {
                let component = world.get::<C>(entity)?;
                let path = world
                    .resource::<Assets<A>>()
                    .and_then(|assets| assets.path(get(component)));
                Some(path.map_or(ScriptValue::Nil, VirtualPath::to_script))
            }),
            set: Some(Box::new(move |world, entity, value| {
                let path = convert::<VirtualPath>(value, world)?;
                let handle = load_asset::<A>(world, &path)
                    .ok_or_else(|| format!("cannot load `{path}`: the game has no files"))?;
                set(component_mut::<C>(world, entity)?, handle);
                Ok(())
            })),
        });
        self
    }

    /// A method scripts call with an entity and an argument of type `T`: `Ball.shoot(ball, velocity_change)`.
    pub fn method<T: ScriptType + 'static>(
        &mut self,
        name: &'static str,
        call: fn(&mut C, T),
    ) -> &mut Self {
        self.methods.push(Method {
            name,
            argument_type: T::LUAU_TYPE,
            call: Box::new(move |world, entity, value| {
                let value = convert::<T>(value, world)?;
                call(component_mut::<C>(world, entity)?, value);
                Ok(())
            }),
        });
        self
    }

    /// Lets scripts add the component, made by `construct` then given the fields they list:
    /// `PointLight[torch] = { intensity_lm = 800 }`, or in `world.spawn`.
    pub fn constructed_by(&mut self, construct: fn() -> C) -> &mut Self {
        self.construct = Some(construct);
        self
    }
}

/// Adds a component, as its constructor makes it, to an entity.
type Inserter = Box<dyn Fn(&mut World, Entity) -> Result<(), String> + Send + Sync>;

/// A component's description with its type erased: what the scripts' API works from.
pub(crate) struct ComponentAccess {
    pub(crate) name: &'static str,
    type_id: TypeId,
    pub(crate) value: Option<Value>,
    pub(crate) fields: Vec<Field>,
    pub(crate) methods: Vec<Method>,
    /// Adds the component, as constructed, to an entity, replacing the one it has.
    pub(crate) insert_constructed: Option<Inserter>,
    pub(crate) has: fn(&World, Entity) -> bool,
    pub(crate) remove: fn(&mut World, Entity),
    /// Every entity with the component, sorted.
    pub(crate) entities: fn(&mut World) -> Vec<Entity>,
}

impl ComponentAccess {
    /// What scripts see of `C`.
    pub(crate) fn of<C: ScriptComponent>() -> Self {
        let mut description = ComponentDescription::<C>::new();
        C::describe(&mut description);
        let ComponentDescription {
            value,
            fields,
            methods,
            construct,
        } = description;
        Self {
            name: C::NAME,
            type_id: TypeId::of::<C>(),
            value,
            fields,
            methods,
            insert_constructed: construct.map(|construct| {
                Box::new(move |world: &mut World, entity| insert(world, entity, construct()))
                    as Inserter
            }),
            has: |world, entity| world.get::<C>(entity).is_some(),
            remove: |world, entity| {
                // Nothing to remove from an entity no longer alive.
                world.remove::<C>(entity).ok();
            },
            entities: |world| {
                let mut entities: Vec<Entity> = QueryState::<Entity, With<C>>::new(world)
                    .iter(world)
                    .collect();
                entities.sort_unstable();
                entities
            },
        }
    }

    /// Whether this is what scripts see of `C`.
    pub(crate) fn is<C: 'static>(&self) -> bool {
        self.type_id == TypeId::of::<C>()
    }

    /// The field named `name`, if the component has one.
    pub(crate) fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.name == name)
    }

    /// The method named `name`, if the component has one.
    pub(crate) fn method(&self, name: &str) -> Option<&Method> {
        self.methods.iter().find(|method| method.name == name)
    }

    /// Sets the component of `entity` from what a script assigned: a value, or a table of fields (`fields`), or
    /// `nil`, which removes it.
    pub(crate) fn assign(
        &self,
        world: &mut World,
        entity: Entity,
        assigned: Assigned<'_>,
    ) -> Result<(), String> {
        match (assigned, &self.value, &self.insert_constructed) {
            (Assigned::Nothing, ..) => {
                (self.remove)(world, entity);
                Ok(())
            }
            (Assigned::Value(value), Some(access), _) => (access.set)(world, entity, value),
            // An empty table is an empty list, for a component whose value is a list.
            (Assigned::Fields([]), Some(access), _) => {
                (access.set)(world, entity, &ScriptValue::List(Vec::new()))
            }
            (Assigned::Fields(fields), None, Some(insert)) => {
                if let Some((name, _)) = fields.iter().find(|(name, _)| self.field(name).is_none())
                {
                    return Err(self.no_field(name));
                }
                insert(world, entity)?;
                // In the order the component describes its fields, whatever the table's: a shape is set before
                // its radius.
                self.fields.iter().try_for_each(|field| {
                    let Some((_, value)) = fields.iter().find(|(name, _)| name == field.name)
                    else {
                        return Ok(());
                    };
                    let set = field
                        .set
                        .as_ref()
                        .ok_or_else(|| self.read_only_field(field.name))?;
                    set(world, entity, value)
                })
            }
            (Assigned::Value(value), None, _) => Err(format!(
                "`{}` is given a {}: it takes a table of its fields",
                self.name,
                value.kind()
            )),
            (Assigned::Fields(_), Some(access), _) => Err(format!(
                "`{}` is given a table: it takes a {}",
                self.name, access.luau_type
            )),
            (Assigned::Fields(_), None, None) => Err(format!(
                "scripts cannot add `{}`: the engine adds it",
                self.name
            )),
        }
    }

    /// The error of a field the component does not have.
    pub(crate) fn no_field(&self, name: &str) -> String {
        let mut known = String::new();
        for (index, field) in self.fields.iter().enumerate() {
            let separator = if index == 0 { "" } else { ", " };
            // Writing to a `String` cannot fail.
            write!(known, "{separator}{}", field.name).ok();
        }
        format!(
            "`{}` has no field `{name}` (its fields: {known})",
            self.name
        )
    }

    /// The error of a write to a field scripts only read.
    pub(crate) fn read_only_field(&self, name: &str) -> String {
        format!("`{}.{name}` is read only", self.name)
    }
}

/// What a script assigned to a component.
pub(crate) enum Assigned<'a> {
    /// `nil`: the component is removed.
    Nothing,
    /// A value, for a component that is one value.
    Value(&'a ScriptValue),
    /// A table of fields, by name, sorted; set in the order the component describes them.
    Fields(&'a [(String, ScriptValue)]),
}

/// The getter of a field of type `T` read by `get`.
fn getter<C: Component, T: ScriptType + 'static>(get: fn(&C) -> T) -> Getter {
    Box::new(move |world, entity| {
        world
            .get::<C>(entity)
            .map(|component| get(component).to_script())
    })
}

/// What reads a field `get` gives `None` for where the component lacks it: `nil` to scripts.
fn optional_getter<C: Component, T: ScriptType + 'static>(get: fn(&C) -> Option<T>) -> Getter {
    Box::new(move |world, entity| {
        world
            .get::<C>(entity)
            .map(|component| get(component).map_or(ScriptValue::Nil, |value| value.to_script()))
    })
}

/// `value` as a `T`, or the error a script gets.
fn convert<T: ScriptType>(value: &ScriptValue, world: &World) -> Result<T, String> {
    T::from_script(value, world)
        .ok_or_else(|| format!("expects a {}, not a {}", T::LUAU_TYPE, value.kind()))
}

/// The component `C` of `entity`, or the error a script gets.
fn component_mut<C: ScriptComponent>(world: &mut World, entity: Entity) -> Result<&mut C, String> {
    world
        .get_mut::<C>(entity)
        .ok_or_else(|| format!("the entity has no `{}`", C::NAME))
}

/// Adds `component` to `entity`, replacing the one it has.
fn insert<C: Component>(world: &mut World, entity: Entity, component: C) -> Result<(), String> {
    world
        .insert(entity, component)
        .map(drop)
        .map_err(|_| "the entity no longer exists".to_owned())
}
