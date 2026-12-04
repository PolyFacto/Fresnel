//! Bundles: the sets of components an entity is spawned with.

use crate::archetype::Archetype;
use crate::column::typed_mut;
use crate::component::{Component, ComponentId, Components};

/// A set of components to spawn an entity with: one component, or a tuple of bundles.
///
/// Tuples hold up to 8 bundles, and may nest. A bundle holds each component type at most once.
///
/// ```
/// use fresnel_ecs::{Component, World};
///
/// struct Position(f32, f32);
/// impl Component for Position {}
///
/// struct Velocity(f32, f32);
/// impl Component for Velocity {}
///
/// let mut world = World::new();
/// let still = world.spawn(Position(0.0, 0.0));
/// let moving = world.spawn((Position(0.0, 0.0), Velocity(1.0, 0.0)));
/// let empty = world.spawn(());
/// ```
pub trait Bundle: sealed::BundleImpl {}

impl<T: sealed::BundleImpl> Bundle for T {}

pub(crate) mod sealed {
    use super::{Archetype, ComponentId, Components};

    /// What a [`Bundle`](super::Bundle) does, out of reach of other crates so that they cannot
    /// implement it.
    pub trait BundleImpl: Send + Sync + 'static {
        /// Registers the components of the bundle, and appends their identifiers to `ids`, in
        /// the order of the bundle.
        fn register(components: &mut Components, ids: &mut Vec<ComponentId>);

        /// Pushes the components of the bundle to their columns in `archetype`, which has
        /// exactly these components.
        fn push(self, components: &Components, archetype: &mut Archetype);
    }
}

impl<C: Component> sealed::BundleImpl for C {
    fn register(components: &mut Components, ids: &mut Vec<ComponentId>) {
        ids.push(components.register::<C>());
    }

    fn push(self, components: &Components, archetype: &mut Archetype) {
        let id = components.id::<C>().expect("the bundle was registered");
        typed_mut::<C>(archetype.component_column_mut(id)).push(self);
    }
}

impl sealed::BundleImpl for () {
    fn register(_components: &mut Components, _ids: &mut Vec<ComponentId>) {}

    fn push(self, _components: &Components, _archetype: &mut Archetype) {}
}

/// Implements [`Bundle`] for the tuple of the given bundles, each named by a type and a binding.
macro_rules! impl_bundle {
    ($($bundle:ident $value:ident),+) => {
        impl<$($bundle: sealed::BundleImpl),+> sealed::BundleImpl for ($($bundle,)+) {
            fn register(components: &mut Components, ids: &mut Vec<ComponentId>) {
                $($bundle::register(components, ids);)+
            }

            fn push(self, components: &Components, archetype: &mut Archetype) {
                let ($($value,)+) = self;
                $($value.push(components, archetype);)+
            }
        }
    };
}

impl_bundle!(A a);
impl_bundle!(A a, B b);
impl_bundle!(A a, B b, C c);
impl_bundle!(A a, B b, C c, D d);
impl_bundle!(A a, B b, C c, D d, E e);
impl_bundle!(A a, B b, C c, D d, E e, F f);
impl_bundle!(A a, B b, C c, D d, E e, F f, G g);
impl_bundle!(A a, B b, C c, D d, E e, F f, G g, H h);
