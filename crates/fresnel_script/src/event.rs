//! Events: what happens in the game, reported to the scripts that handle it.

use std::borrow::Cow;
use std::marker::PhantomData;
use std::mem;

use fresnel_ecs::{Entity, Resource, World};

use crate::side::Side;
use crate::value::ScriptValue;

/// Something that happened, which scripts handle in their `on_<name>` functions: `on_ball_rest(state, event)`.
///
/// An event has a name (`ball_rest`, `torch_lit`: a Luau identifier), plain [fields](ScriptValue), and may
/// **target** an entity: the scripts attached to that entity handle it, besides the game's scripts, which handle
/// every event.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptEvent {
    name: Cow<'static, str>,
    target: Option<Entity>,
    fields: Vec<(Cow<'static, str>, ScriptValue)>,
}

impl ScriptEvent {
    /// An event named `name`, without target or field.
    #[must_use]
    pub fn new(name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            name: name.into(),
            target: None,
            fields: Vec::new(),
        }
    }

    /// The event, targeting `entity`: the scripts attached to it handle it too.
    #[must_use]
    pub fn target(mut self, entity: Entity) -> Self {
        self.target = Some(entity);
        self
    }

    /// The event, with its field `name` set to `value`.
    #[must_use]
    pub fn with(mut self, name: impl Into<Cow<'static, str>>, value: ScriptValue) -> Self {
        self.fields.push((name.into(), value));
        self
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The entity it targets, if any.
    #[must_use]
    pub fn targeted(&self) -> Option<Entity> {
        self.target
    }

    /// Its field `name`, if it has one.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&ScriptValue> {
        self.fields
            .iter()
            .find_map(|(field, value)| (field == name).then_some(value))
    }

    /// Its fields, in the order they were given.
    pub fn fields(&self) -> impl Iterator<Item = (&str, &ScriptValue)> {
        self.fields
            .iter()
            .map(|(name, value)| (name.as_ref(), value))
    }
}

/// The events of one side's scripts (`S`), a resource: those waiting for the scripts' next run, and those
/// delivered at their last run.
///
/// Every event is delivered at the next run of the scripts, in the order sent: an event a script sends during a
/// tick is handled at the next tick, so that no chain of events can loop within a tick. Engine crates send their
/// events before the scripts run, so the scripts handle them in the tick they happen. The presentation's scripts
/// also receive every event the simulation's scripts were delivered during the frame's ticks.
pub struct ScriptEvents<S> {
    waiting: Vec<ScriptEvent>,
    delivered: Vec<ScriptEvent>,
    side: PhantomData<fn() -> S>,
}

impl<S: Side> Resource for ScriptEvents<S> {}

impl<S> Default for ScriptEvents<S> {
    fn default() -> Self {
        Self {
            waiting: Vec::new(),
            delivered: Vec::new(),
            side: PhantomData,
        }
    }
}

impl<S> ScriptEvents<S> {
    /// Sends `event` to the scripts, which handle it at their next run.
    pub fn send(&mut self, event: ScriptEvent) {
        self.waiting.push(event);
    }

    /// The events delivered at the scripts' last run, in order: how the game's Rust code sees what scripts sent.
    #[must_use]
    pub fn delivered(&self) -> &[ScriptEvent] {
        &self.delivered
    }

    /// Takes the waiting events for delivery: they become [`delivered`](Self::delivered).
    pub(crate) fn deliver(&mut self) -> &[ScriptEvent] {
        self.delivered.clear();
        mem::swap(&mut self.waiting, &mut self.delivered);
        &self.delivered
    }
}

/// An event an engine crate or a game reports to scripts, as the type definitions describe it.
#[derive(Clone, Copy, Debug)]
pub struct EventType {
    /// Its name: scripts handle it in `on_<name>`.
    pub name: &'static str,
    /// What it means, written above its handler's type.
    pub description: &'static str,
    /// Its fields, each a name and a Luau type: `("ball", "Entity")`.
    pub fields: &'static [(&'static str, &'static str)],
    /// Whether it targets an entity, whose scripts handle it too.
    pub is_targeted: bool,
}

/// Reports the events of a tick that happened in an engine crate's resources: called by the simulation's scripts
/// before they run, in the tick.
pub type EventSource = fn(&World, &mut ScriptEvents<crate::Simulation>);
