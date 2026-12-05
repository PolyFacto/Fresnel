//! The actions a game declares, their handles, and the bindings of each one.

use std::fmt::Debug;

use crate::{Axis2dBinding, AxisBinding, ButtonBinding};

/// A kind of action: [`ButtonAction`], [`AxisAction`] or [`Axis2dAction`].
///
/// The handle of an action is returned by [`Input`](crate::Input) when the action is declared,
/// and names it in the bindings and in the [`ActionState`](crate::ActionState). A handle is only
/// meaningful for the input that declared it. The trait is sealed: the engine defines the three
/// kinds.
pub trait Action: Copy + Debug + Eq + sealed::Sealed + 'static {
    /// What an action of this kind is bound to.
    type Binding: Copy + Debug + Eq;
}

/// An action that is pressed or released, such as "jump" or "attack".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ButtonAction(u16);

/// An action with a value from `-1.0` to `1.0`, such as "zoom".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AxisAction(u16);

/// An action with a vector no longer than `1.0`, such as "move", with `x` to the right and `y`
/// down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Axis2dAction(u16);

/// The names and the bindings of the actions of one kind, indexed by their handles.
#[derive(Debug)]
pub struct ActionSet<A: Action> {
    pub(crate) names: Vec<String>,
    pub(crate) bindings: Vec<Vec<A::Binding>>,
}

impl<A: Action> Default for ActionSet<A> {
    fn default() -> Self {
        Self {
            names: Vec::new(),
            bindings: Vec::new(),
        }
    }
}

impl<A: Action> ActionSet<A> {
    /// The handle of the action named `name`, if one of this kind is.
    pub(crate) fn find(&self, name: &str) -> Option<A> {
        let index = self.names.iter().position(|known| known == name)?;
        Some(A::from_index(index))
    }

    /// Adds an action without bindings, and returns its handle.
    pub(crate) fn add(&mut self, name: String) -> A {
        let action = A::from_index(self.names.len());
        self.names.push(name);
        self.bindings.push(Vec::new());
        action
    }
}

/// The actions of the three kinds.
#[derive(Debug, Default)]
pub struct ActionSets {
    pub(crate) buttons: ActionSet<ButtonAction>,
    pub(crate) axes: ActionSet<AxisAction>,
    pub(crate) axes_2d: ActionSet<Axis2dAction>,
}

impl ActionSets {
    /// Whether an action of any kind is named `name`.
    pub(crate) fn contains(&self, name: &str) -> bool {
        self.buttons.find(name).is_some()
            || self.axes.find(name).is_some()
            || self.axes_2d.find(name).is_some()
    }
}

pub(crate) mod sealed {
    use super::{ActionSet, ActionSets};

    /// What the input needs from each kind of action. Outside of the crate, this trait cannot be
    /// named, which seals [`Action`](super::Action).
    pub trait Sealed: Sized {
        /// The position of the action among those of its kind.
        fn index(self) -> usize;

        /// The action at `index` among those of its kind.
        fn from_index(index: usize) -> Self;

        /// The actions of this kind.
        fn set(sets: &ActionSets) -> &ActionSet<Self>
        where
            Self: super::Action;

        /// The actions of this kind, to change them.
        fn set_mut(sets: &mut ActionSets) -> &mut ActionSet<Self>
        where
            Self: super::Action;
    }
}

/// Implements [`Action`] for a kind of action, stored in the given field of [`ActionSets`].
macro_rules! impl_action {
    ($action:ident, $binding:ty, $field:ident) => {
        impl Action for $action {
            type Binding = $binding;
        }

        impl sealed::Sealed for $action {
            fn index(self) -> usize {
                usize::from(self.0)
            }

            fn from_index(index: usize) -> Self {
                Self(u16::try_from(index).expect("at most 65 536 actions of each kind"))
            }

            fn set(sets: &ActionSets) -> &ActionSet<Self> {
                &sets.$field
            }

            fn set_mut(sets: &mut ActionSets) -> &mut ActionSet<Self> {
                &mut sets.$field
            }
        }
    };
}

impl_action!(ButtonAction, ButtonBinding, buttons);
impl_action!(AxisAction, AxisBinding, axes);
impl_action!(Axis2dAction, Axis2dBinding, axes_2d);
