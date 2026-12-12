//! What the renderer derives from the assets of an [`Assets`] store, kept in step with it: textures on the GPU,
//! sprite sheets ready to draw. Another store, such as the world an editor plays its game in, starts it over.

use std::marker::PhantomData;

use fresnel_assets::{Asset, Assets, Handle, LoadState, StoreId};

/// A value derived from each asset of an [`Assets<T>`], under the same handle: made once the asset is ready,
/// made again each time a reload replaces it.
#[derive(Debug)]
pub(crate) struct AssetMirror<T, U> {
    /// By handle index.
    slots: Vec<Mirrored<U>>,
    /// The first slot still waiting: every slot before it is settled.
    first_waiting: usize,
    /// How many entries of [`Assets::reloaded`] were derived again already.
    reloads_seen: usize,
    /// The store derived from; `None` before the first update.
    store: Option<StoreId>,
    _asset: PhantomData<fn() -> T>,
}

/// The value derived from an asset, or why there is none.
#[derive(Debug)]
pub(crate) enum Mirrored<U> {
    /// The asset is still loading.
    Waiting,
    /// Derived from the asset.
    Ready(U),
    /// The asset failed to load.
    Failed,
}

impl<T, U> Default for AssetMirror<T, U> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            first_waiting: 0,
            reloads_seen: 0,
            store: None,
            _asset: PhantomData,
        }
    }
}

impl<T: Asset, U> AssetMirror<T, U> {
    /// Derives with `derive` the value of each asset of `assets` that became ready, or was reloaded, since the
    /// previous call; marks those that failed. Values derived from another store are dropped first: its handles
    /// name other assets.
    pub(crate) fn update(
        &mut self,
        assets: &Assets<T>,
        mut derive: impl FnMut(Handle<T>, &T) -> U,
    ) {
        if self.store != Some(assets.id()) {
            *self = Self {
                store: Some(assets.id()),
                ..Self::default()
            };
        }
        self.add_settled(assets, &mut derive);
        let reloaded = assets.reloaded();
        for &handle in reloaded.get(self.reloads_seen..).unwrap_or_default() {
            if let Some(asset) = assets.get(handle) {
                self.slots[handle.index() as usize] = Mirrored::Ready(derive(handle, asset));
            }
        }
        self.reloads_seen = reloaded.len();
    }

    /// The value derived from the asset of `handle`, or `None` if no update saw that handle.
    pub(crate) fn get(&self, handle: Handle<T>) -> Option<&Mirrored<U>> {
        self.slots.get(handle.index() as usize)
    }

    /// Derives the value of the assets that became ready since the previous call, and marks those that failed.
    fn add_settled(&mut self, assets: &Assets<T>, derive: &mut impl FnMut(Handle<T>, &T) -> U) {
        for handle in assets.handles().skip(self.first_waiting) {
            let index = handle.index() as usize;
            if index == self.slots.len() {
                self.slots.push(Mirrored::Waiting);
            }
            if !matches!(self.slots[index], Mirrored::Waiting) {
                continue;
            }
            if let Some(asset) = assets.get(handle) {
                self.slots[index] = Mirrored::Ready(derive(handle, asset));
            } else if assets.state(handle) == Some(LoadState::Failed) {
                self.slots[index] = Mirrored::Failed;
            }
        }
        while matches!(
            self.slots.get(self.first_waiting),
            Some(Mirrored::Ready(_) | Mirrored::Failed)
        ) {
            self.first_waiting += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test asset: a number, made in code.
    #[derive(Debug)]
    struct Number(u32);

    impl Asset for Number {
        type Error = std::num::ParseIntError;

        fn decode(bytes: &[u8]) -> Result<Self, Self::Error> {
            String::from_utf8_lossy(bytes).parse().map(Self)
        }
    }

    fn doubled(mirror: &AssetMirror<Number, u32>, handle: Handle<Number>) -> Option<u32> {
        match mirror.get(handle) {
            Some(Mirrored::Ready(value)) => Some(*value),
            _ => None,
        }
    }

    #[test]
    fn values_are_derived_once_for_each_ready_asset() {
        let mut assets = Assets::new();
        let mut mirror = AssetMirror::default();
        let first = assets.add(Number(1));
        let mut derived = 0;
        let mut double = |_: Handle<Number>, number: &Number| {
            derived += 1;
            number.0 * 2
        };
        mirror.update(&assets, &mut double);
        let second = assets.add(Number(5));
        mirror.update(&assets, &mut double);
        mirror.update(&assets, &mut double);
        assert_eq!(derived, 2);
        assert_eq!(
            (doubled(&mirror, first), doubled(&mirror, second)),
            (Some(2), Some(10))
        );
        assert!(mirror.get(Handle::from_index(2)).is_none(), "never given");
    }

    #[test]
    fn another_store_starts_the_values_over() {
        let (mut first_store, mut second_store) = (Assets::new(), Assets::new());
        let mut mirror = AssetMirror::default();
        let double = |_: Handle<Number>, number: &Number| number.0 * 2;
        let handle = first_store.add(Number(1));
        first_store.add(Number(2));
        mirror.update(&first_store, double);
        assert_eq!(second_store.add(Number(7)), handle, "the same handle");
        mirror.update(&second_store, double);
        assert_eq!(doubled(&mirror, handle), Some(14));
        assert!(
            mirror.get(Handle::from_index(1)).is_none(),
            "the first store's second asset is forgotten"
        );
        mirror.update(&first_store, double);
        assert_eq!(doubled(&mirror, handle), Some(2));
    }
}
