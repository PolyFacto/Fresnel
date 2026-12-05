//! The handles in the formats of the ECS: what a component or a resource that holds a [`Handle`]
//! writes and reads.
//!
//! A handle is an index, only meaningful for the [`Assets`](crate::Assets) that made it. In the
//! formats, it is written as the path of its asset, relative to the root folder of the assets, and
//! reading a path gives the handle of that path, loaded through the `Assets` reading it.
//!
//! [`Handle`] implements [`Serialize`] and [`Deserialize`] through the `Assets` writing or reading
//! on the current thread, which [`Assets::writing`](crate::Assets::writing) and
//! [`Assets::reading`](crate::Assets::reading) set: outside of them, it fails.

use std::any::TypeId;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::handle::Handle;
use crate::loader::Asset;

/// The handle of each asset already asked for, by type and path.
pub(crate) type Handles = HashMap<(TypeId, PathBuf), u32>;

/// An asset asked for while reading: its type and its path.
pub(crate) type Asked = (TypeId, PathBuf);

/// What the `Assets` writing or reading on a thread tells its handles.
#[derive(Default)]
struct Context {
    mode: Mode,
    /// While writing, the path of each asset, by index.
    paths: Vec<PathBuf>,
    /// While reading, the handles of the `Assets`, which the assets asked for are added to.
    handles: Handles,
    /// While reading, the index the first asset asked for gets.
    first: u32,
    /// While reading, the assets asked for, in the order of their indices from `first`.
    asked: Vec<Asked>,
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
/// Panics if an `Assets` is already writing or reading its handles on the current thread.
fn enter(context: &mut Context, mode: Mode) {
    assert!(
        context.mode == Mode::Idle,
        "an `Assets` writes or reads its handles while another one does, on the same thread"
    );
    context.mode = mode;
}

/// Makes the handles write themselves as the paths of their assets, on the current thread, while
/// it lives.
pub(crate) struct WriteScope(());

impl WriteScope {
    /// Starts writing the handles of the assets whose paths, by index, are `paths`.
    ///
    /// # Panics
    ///
    /// Panics if an `Assets` is already writing or reading its handles on the current thread.
    pub(crate) fn new(paths: &[PathBuf]) -> Self {
        CONTEXT.with_borrow_mut(|context| {
            enter(context, Mode::Writing);
            context.paths.clear();
            context.paths.extend_from_slice(paths);
        });
        Self(())
    }
}

impl Drop for WriteScope {
    fn drop(&mut self) {
        CONTEXT.with_borrow_mut(|context| context.mode = Mode::Idle);
    }
}

/// Makes the paths read give the handles of their assets, on the current thread, until
/// [`leave`](Self::leave).
pub(crate) struct ReadScope(());

impl ReadScope {
    /// Starts reading handles, taking `handles` until [`leave`](Self::leave): a path already in
    /// them gives its handle, and any other is asked for, and gets the next index from `first`.
    ///
    /// # Panics
    ///
    /// Panics, leaving `handles` as they are, if an `Assets` is already writing or reading its
    /// handles on the current thread.
    pub(crate) fn new(handles: &mut Handles, first: u32) -> Self {
        CONTEXT.with_borrow_mut(|context| {
            enter(context, Mode::Reading);
            context.handles = std::mem::take(handles);
            context.first = first;
            context.asked.clear();
        });
        Self(())
    }

    /// Stops reading handles, and gives back the handles, with those of the assets asked for, and
    /// the assets asked for, in the order of their indices.
    #[expect(
        clippy::unused_self,
        reason = "the scope stands for the context of the thread, which it keeps set while it lives"
    )]
    pub(crate) fn leave(&mut self) -> (Handles, Vec<Asked>) {
        CONTEXT.with_borrow_mut(|context| {
            context.mode = Mode::Idle;
            (
                std::mem::take(&mut context.handles),
                std::mem::take(&mut context.asked),
            )
        })
    }
}

impl<T> Serialize for Handle<T> {
    /// Writes the path of the asset, relative to the root folder, in the `Assets` writing.
    ///
    /// # Errors
    ///
    /// Fails if no `Assets` is writing its handles on the current thread, if it holds no asset at
    /// the index of the handle, or if the path is not valid UTF-8. A handle is an index, which
    /// does not say which `Assets` made it: a handle made by another `Assets` writes the path of
    /// the asset at its index, if any.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let index = self.index();
        let path = CONTEXT.with_borrow(|context| {
            if context.mode != Mode::Writing {
                return Err(S::Error::custom(
                    "a handle is only written within `Assets::writing`",
                ));
            }
            let path = context.paths.get(index as usize).ok_or_else(|| {
                S::Error::custom(format_args!("no asset {index} in the `Assets` writing"))
            })?;
            path.to_str().map(str::to_owned).ok_or_else(|| {
                S::Error::custom(format_args!(
                    "the path `{}` of an asset is not valid UTF-8",
                    path.display()
                ))
            })
        })?;
        serializer.serialize_str(&path)
    }
}

impl<'de, T: Asset> Deserialize<'de> for Handle<T> {
    /// Reads the path of an asset, relative to the root folder, and gives its handle in the
    /// `Assets` reading, which starts loading it if it was not asked for yet.
    ///
    /// # Errors
    ///
    /// Fails if no `Assets` is reading its handles on the current thread, or if it already holds
    /// 2³² assets.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let path = PathBuf::from(String::deserialize(deserializer)?);
        CONTEXT.with_borrow_mut(|context| {
            if context.mode != Mode::Reading {
                return Err(D::Error::custom(
                    "a handle is only read within `Assets::reading`",
                ));
            }
            let key = (TypeId::of::<T>(), path);
            if let Some(&index) = context.handles.get(&key) {
                return Ok(Handle::new(index));
            }
            let index = u32::try_from(context.asked.len())
                .ok()
                .and_then(|asked| context.first.checked_add(asked))
                .ok_or_else(|| D::Error::custom("an `Assets` holds at most 2³² assets"))?;
            context.handles.insert(key.clone(), index);
            context.asked.push(key);
            Ok(Handle::new(index))
        })
    }
}
