//! Bundles: the tuples of components an entity is spawned with.

use std::any::{self, TypeId};
use std::collections::HashMap;

use crate::archetype::{ArchetypeId, Archetypes};
use crate::column::{Column, ColumnCell, typed_mut};
use crate::component::{Component, ComponentInfo, Components, sort_finding_duplicate};

/// A set of components an entity is spawned with: a tuple of up to 8 distinct [`Component`] types, or `()` for
/// none.
///
/// ```
/// # struct Position; impl fresnel_ecs::Component for Position {}
/// # struct Velocity; impl fresnel_ecs::Component for Velocity {}
/// let mut world = fresnel_ecs::World::new();
/// let moving = world.spawn((Position, Velocity));
/// let fixed = world.spawn((Position,));
/// let bare = world.spawn(());
/// ```
///
/// Implemented by the engine only (sealed).
pub trait Bundle: sealed::BundleComponents + Send + 'static {}

mod sealed {
    use crate::column::ColumnCell;
    use crate::component::ComponentInfo;

    /// The operations of [`Bundle`](super::Bundle), hidden from its users.
    pub trait BundleComponents {
        /// Appends the metadata of each component, in tuple order.
        fn component_infos(infos: &mut Vec<ComponentInfo>);

        /// Pushes each component, in tuple order, to `columns[field_columns[i]]`.
        fn push_into(self, columns: &mut [ColumnCell], field_columns: &[usize]);
    }
}

/// Pushes `component` to `column`, a column of `C`.
fn push_component<C: Component>(column: &mut dyn Column, component: C) {
    typed_mut::<C>(column).push(component);
}

impl sealed::BundleComponents for () {
    fn component_infos(_: &mut Vec<ComponentInfo>) {}

    fn push_into(self, _: &mut [ColumnCell], _: &[usize]) {}
}

impl Bundle for () {}

/// Implements [`Bundle`] for a tuple of components, named by type parameter and binding.
macro_rules! impl_bundle {
    ($(($component:ident, $value:ident)),+) => {
        impl<$($component: Component),+> sealed::BundleComponents for ($($component,)+) {
            fn component_infos(infos: &mut Vec<ComponentInfo>) {
                $(infos.push(ComponentInfo::of::<$component>());)+
            }

            fn push_into(self, columns: &mut [ColumnCell], field_columns: &[usize]) {
                let ($($value,)+) = self;
                let mut field_columns = field_columns.iter();
                $(
                    let column = *field_columns.next().expect("one column per bundle field");
                    push_component(&mut **columns[column].get_mut(), $value);
                )+
            }
        }

        impl<$($component: Component),+> Bundle for ($($component,)+) {}
    };
}

impl_bundle!((A, a));
impl_bundle!((A, a), (B, b));
impl_bundle!((A, a), (B, b), (C, c));
impl_bundle!((A, a), (B, b), (C, c), (D, d));
impl_bundle!((A, a), (B, b), (C, c), (D, d), (E, e));
impl_bundle!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f));
impl_bundle!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f), (G, g));
impl_bundle!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h)
);

/// Where a bundle type's components go: its archetype, and the table column of each tuple field.
pub(crate) struct BundleInfo {
    archetype: ArchetypeId,
    field_columns: Box<[usize]>,
}

impl BundleInfo {
    /// Registers `B`'s components and finds (or creates) its archetype.
    ///
    /// # Panics
    ///
    /// If `B` holds the same component type twice.
    fn new<B: Bundle>(components: &mut Components, archetypes: &mut Archetypes) -> Self {
        let mut infos = Vec::new();
        B::component_infos(&mut infos);
        let ids: Vec<_> = infos
            .into_iter()
            .map(|info| components.register(info))
            .collect();
        let mut sorted = ids.clone();
        if let Some(duplicate) = sort_finding_duplicate(&mut sorted) {
            panic!(
                "bundle {} holds component {} twice",
                any::type_name::<B>(),
                components.info(duplicate).name()
            );
        }
        let archetype = archetypes.get_or_create(&sorted, components);
        let field_columns = ids
            .iter()
            .map(|id| {
                sorted
                    .binary_search(id)
                    .expect("every field's component is in the set")
            })
            .collect();
        Self {
            archetype,
            field_columns,
        }
    }

    pub(crate) fn archetype(&self) -> ArchetypeId {
        self.archetype
    }

    pub(crate) fn field_columns(&self) -> &[usize] {
        &self.field_columns
    }
}

/// The [`BundleInfo`] of every bundle type a world has spawned, so that a spawn looks up one type.
#[derive(Default)]
pub(crate) struct Bundles {
    infos: HashMap<TypeId, BundleInfo>,
}

impl Bundles {
    /// The info of `B`, computed on its first use.
    ///
    /// # Panics
    ///
    /// If `B` holds the same component type twice.
    pub(crate) fn info<B: Bundle>(
        &mut self,
        components: &mut Components,
        archetypes: &mut Archetypes,
    ) -> &BundleInfo {
        self.infos
            .entry(TypeId::of::<B>())
            .or_insert_with(|| BundleInfo::new::<B>(components, archetypes))
    }
}
