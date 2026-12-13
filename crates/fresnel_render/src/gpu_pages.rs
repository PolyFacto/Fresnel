//! The atlas pages of packed sprites on the GPU: every layer of a page in one bind group, which the sprite pass
//! binds to draw the page's sprites.

use fresnel_assets::SpriteLayer;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindingResource, Device, TextureView,
};

use crate::gpu_textures::{
    GpuTextures, TEXTURE_BINDING, TextureState, sampler_binding, sampler_entry, texture_entry,
};
use crate::sprite_sheet::{SheetPage, SpritePage};

/// Layers of a page.
const LAYERS: usize = SpriteLayer::ALL.len();

/// Where each layer of a page is bound in group 1, in the order of [`SpriteLayer::ALL`]
/// (`shaders/sprites.wgsl`): the albedo where plain sprites bind their texture, the others after the sampler.
const LAYER_BINDINGS: [u32; LAYERS] = [TEXTURE_BINDING, 2, 3, 4, 5, 6];

/// Every page of the sprite sheets on the GPU, by [`SpritePage`] index. A page is ready once each of its layers
/// is; a layer that reloads makes it bind the new copy.
pub(crate) struct GpuPages {
    layout: BindGroupLayout,
    pages: Vec<GpuPage>,
    /// Whether decals land on each page's sprites, by [`SpritePage`] index (ADR 0081).
    takes_decals: Vec<bool>,
}

/// A page on the GPU.
enum GpuPage {
    /// A layer is still loading.
    Waiting,
    /// Every layer is on the GPU.
    Ready {
        bind_group: BindGroup,
        /// The copy of each layer it binds ([`GpuTexture::upload`](crate::gpu_textures::GpuTexture)).
        uploads: [u64; LAYERS],
    },
    /// A layer failed to load.
    Failed,
}

/// What the sprite pass binds to draw a page's sprites.
pub(crate) enum PageBinding<'a> {
    /// This bind group: every layer of the page.
    Ready(&'a BindGroup),
    /// Nothing: a layer failed to load. The page's sprites show the checkerboard.
    Failed,
    /// Nothing yet: a layer is still loading.
    Loading,
}

/// Where the loading of a layer, or of a whole page, stands.
#[derive(Debug, PartialEq, Eq)]
enum Loaded<T> {
    Ready(T),
    Waiting,
    Failed,
}

/// Where the loading of a page stands, given its layers': failed as soon as one failed, waiting while one has not
/// arrived, else ready with every layer.
fn page_loaded<T>(layers: [Loaded<T>; LAYERS]) -> Loaded<[T; LAYERS]> {
    if layers.iter().any(|layer| matches!(layer, Loaded::Failed)) {
        return Loaded::Failed;
    }
    let ready = layers.map(|layer| match layer {
        Loaded::Ready(layer) => Some(layer),
        Loaded::Waiting | Loaded::Failed => None,
    });
    if ready.iter().all(Option::is_some) {
        Loaded::Ready(ready.map(|layer| layer.expect("every layer is ready")))
    } else {
        Loaded::Waiting
    }
}

impl GpuPages {
    pub(crate) fn new(device: &Device) -> Self {
        let mut entries = LAYER_BINDINGS.map(texture_entry).to_vec();
        entries.push(sampler_entry());
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("render.page"),
            entries: &entries,
        });
        Self {
            layout,
            pages: Vec::new(),
            takes_decals: Vec::new(),
        }
    }

    /// How pipelines declare a page: their group 1.
    pub(crate) fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    /// Binds the layers of each of `pages` that became ready, or whose layers were copied again, from
    /// `textures`.
    pub(crate) fn update(&mut self, device: &Device, textures: &GpuTextures, pages: &[SheetPage]) {
        self.pages.resize_with(pages.len(), || GpuPage::Waiting);
        self.takes_decals.clear();
        self.takes_decals
            .extend(pages.iter().map(|page| page.takes_decals));
        for (page, sheet_page) in self.pages.iter_mut().zip(pages) {
            let layers = sheet_page.layers.map(|layer| match textures.get(layer) {
                TextureState::Ready(texture) => Loaded::Ready(texture),
                TextureState::Failed => Loaded::Failed,
                TextureState::Loading | TextureState::Unknown => Loaded::Waiting,
            });
            match page_loaded(layers) {
                Loaded::Ready(layers) => {
                    let uploads = layers.map(|layer| layer.upload);
                    if !matches!(page, GpuPage::Ready { uploads: bound, .. } if *bound == uploads) {
                        let views = layers.map(|layer| &layer.view);
                        *page = GpuPage::Ready {
                            bind_group: bind_page(device, &self.layout, textures, views),
                            uploads,
                        };
                    }
                }
                Loaded::Failed => *page = GpuPage::Failed,
                // A page reloading keeps its previous layers until the new ones arrive.
                Loaded::Waiting => {}
            }
        }
    }

    /// Whether decals land on the sprites of `page` (ADR 0081).
    pub(crate) fn takes_decals(&self, page: SpritePage) -> bool {
        self.takes_decals
            .get(page.index() as usize)
            .copied()
            .unwrap_or(false)
    }

    /// What the sprite pass binds to draw the sprites of `page`.
    pub(crate) fn binding(&self, page: SpritePage) -> PageBinding<'_> {
        match self.pages.get(page.index() as usize) {
            Some(GpuPage::Ready { bind_group, .. }) => PageBinding::Ready(bind_group),
            Some(GpuPage::Failed) => PageBinding::Failed,
            Some(GpuPage::Waiting) | None => PageBinding::Loading,
        }
    }
}

/// The bind group of a page whose layers are `views`, read through the sampler of `textures`, for pipelines
/// declaring `layout` (a [`GpuPages::layout`]).
fn bind_page(
    device: &Device,
    layout: &BindGroupLayout,
    textures: &GpuTextures,
    views: [&TextureView; LAYERS],
) -> BindGroup {
    let mut entries: Vec<BindGroupEntry<'_>> = LAYER_BINDINGS
        .into_iter()
        .zip(views)
        .map(|(binding, view)| BindGroupEntry {
            binding,
            resource: BindingResource::TextureView(view),
        })
        .collect();
    entries.push(sampler_binding(textures.sampler()));
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("render.page"),
        layout,
        entries: &entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use Loaded::{Failed, Ready, Waiting};

    #[test]
    fn a_page_is_ready_once_every_layer_is() {
        assert_eq!(
            page_loaded([Ready(1), Ready(2), Ready(3), Ready(4), Ready(5), Ready(6)]),
            Ready([1, 2, 3, 4, 5, 6])
        );
        assert_eq!(
            page_loaded([Ready(1), Ready(2), Waiting, Ready(4), Ready(5), Ready(6)]),
            Waiting
        );
    }

    #[test]
    fn a_page_fails_with_any_layer() {
        assert_eq!(
            page_loaded([Waiting, Ready(2), Ready(3), Ready(4), Ready(5), Failed]),
            Failed
        );
    }
}
