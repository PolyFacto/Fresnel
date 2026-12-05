//! The handles of the entities in the formats: what a component or a resource that refers to an
//! entity writes and reads.
//!
//! An [`Entity`] is only meaningful for the world that made it. In the formats, an entity is named
//! by its index in the world that wrote it, and a reference to an entity that was not alive then
//! is written as none. Reading gives each entity of the data a new handle in the world it is read
//! into, and each reference the handle of the entity it names, or a handle that is never alive.
//!
//! [`Entity`] implements [`Serialize`] and [`Deserialize`] through the world being written or read
//! on the current thread, which [`WriteScope`] and [`ReadScope`] set: outside of them, it fails.

use std::cell::RefCell;

use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::entity::{Entities, Entity};

/// What the world being written or read on a thread tells its entities.
#[derive(Default)]
struct Context {
    mode: Mode,
    /// The entities of the world being written.
    written: Entities,
    /// The indices of the entities of the data being read, sorted.
    ids: Vec<u32>,
    /// The handle each of them gets in the world it is read into, in the same order.
    handles: Vec<Entity>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Mode {
    #[default]
    Idle,
    Writing,
    Reading,
}

thread_local! {
    static CONTEXT: RefCell<Context> = RefCell::new(Context::default());
}

/// Starts using `mode` on the current thread.
///
/// # Panics
///
/// Panics if a world is already being written or read on the current thread.
fn enter(context: &mut Context, mode: Mode) {
    assert!(
        context.mode == Mode::Idle,
        "a world is written or read while another one is, on the same thread"
    );
    context.mode = mode;
}

/// Makes the entities write themselves for a world, on the current thread, while it lives.
pub(crate) struct WriteScope(());

impl WriteScope {
    /// Starts writing the world whose entities are `entities`.
    ///
    /// # Panics
    ///
    /// Panics if a world is already being written or read on the current thread.
    pub(crate) fn new(entities: &Entities) -> Self {
        CONTEXT.with_borrow_mut(|context| {
            enter(context, Mode::Writing);
            context.written.copy_from(entities);
        });
        Self(())
    }
}

impl Drop for WriteScope {
    fn drop(&mut self) {
        CONTEXT.with_borrow_mut(|context| context.mode = Mode::Idle);
    }
}

/// Makes the entities read themselves for a world, on the current thread, while it lives.
pub(crate) struct ReadScope(());

#[expect(
    clippy::unused_self,
    reason = "the scope stands for the context of the thread, which it keeps set while it lives"
)]
impl ReadScope {
    /// Starts reading data whose entities are `ids`, sorted, each of them getting the handle at
    /// the same position in `handles`.
    ///
    /// # Panics
    ///
    /// Panics if a world is already being written or read on the current thread.
    pub(crate) fn new(ids: Vec<u32>, handles: Vec<Entity>) -> Self {
        debug_assert!(ids.is_sorted() && ids.len() == handles.len());
        CONTEXT.with_borrow_mut(|context| {
            enter(context, Mode::Reading);
            context.ids = ids;
            context.handles = handles;
        });
        Self(())
    }

    /// The position of the entity `id` of the data among its entities, and its handle, or `None`
    /// if the data has no entity `id`.
    pub(crate) fn find(&self, id: u32) -> Option<(usize, Entity)> {
        CONTEXT.with_borrow(|context| find(context, id))
    }

    /// The number of entities of the data.
    pub(crate) fn len(&self) -> usize {
        CONTEXT.with_borrow(|context| context.ids.len())
    }

    /// The handle of the entity at `position` among the entities of the data.
    pub(crate) fn handle(&self, position: usize) -> Entity {
        CONTEXT.with_borrow(|context| context.handles[position])
    }
}

impl Drop for ReadScope {
    fn drop(&mut self) {
        CONTEXT.with_borrow_mut(|context| {
            context.mode = Mode::Idle;
            // Unlike the entities of a world written, which each write copies over, the entities of
            // the data read are not reused: their memory is given back.
            context.ids = Vec::new();
            context.handles = Vec::new();
        });
    }
}

fn find(context: &Context, id: u32) -> Option<(usize, Entity)> {
    let position = context.ids.binary_search(&id).ok()?;
    Some((position, context.handles[position]))
}

impl Serialize for Entity {
    /// Writes the index of the entity, or none if it is not alive, in the world being written.
    ///
    /// # Errors
    ///
    /// Fails if no world is being written on the current thread.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let alive = CONTEXT.with_borrow(|context| {
            (context.mode == Mode::Writing).then(|| context.written.location(*self).is_some())
        });
        match alive {
            Some(true) => serializer.serialize_some(&self.index()),
            Some(false) => serializer.serialize_none(),
            None => Err(S::Error::custom(
                "an entity is only written as part of the state of a world",
            )),
        }
    }
}

impl<'de> Deserialize<'de> for Entity {
    /// Reads the index of an entity, and gives the handle of that entity in the world being read
    /// into, or a handle that is never alive for none.
    ///
    /// # Errors
    ///
    /// Fails if no world is being read on the current thread, or if the data has no entity at the
    /// index read.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = Option::<u32>::deserialize(deserializer)?;
        CONTEXT.with_borrow(|context| {
            if context.mode != Mode::Reading {
                return Err(D::Error::custom(
                    "an entity is only read as part of the state of a world",
                ));
            }
            let Some(id) = id else {
                return Ok(Entity::DANGLING);
            };
            find(context, id)
                .map(|(_, handle)| handle)
                .ok_or_else(|| D::Error::custom(format_args!("no entity {id} in the data")))
        })
    }
}
