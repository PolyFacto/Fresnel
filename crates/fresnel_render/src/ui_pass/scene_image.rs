//! The image the scene is drawn into when an interface shows it in a panel, rather than across the window.

use fresnel_core::math::UVec2;
use wgpu::{BindGroup, BindGroupLayout, Device, Sampler, TextureFormat, TextureView};

use crate::gpu_textures::create_bind_group;
use crate::render_target::RenderTarget;

/// The scene's image, the size of the panel showing it, and what the interface reads it through.
pub(super) struct SceneImage {
    view: TextureView,
    size: UVec2,
    bind_group: BindGroup,
}

impl SceneImage {
    /// An image of `size` pixels in the window's `format`, which the passes drawing into the window draw into
    /// instead, read by the UI shader through `layout` and `sampler`.
    pub(super) fn new(
        device: &Device,
        format: TextureFormat,
        size: UVec2,
        (layout, sampler): (&BindGroupLayout, &Sampler),
    ) -> Self {
        let view = RenderTarget {
            label: "render.ui.scene",
            format,
        }
        .create(device, size);
        let bind_group = create_bind_group(device, layout, sampler, &view);
        Self {
            view,
            size,
            bind_group,
        }
    }

    pub(super) fn view(&self) -> &TextureView {
        &self.view
    }

    pub(super) fn size(&self) -> UVec2 {
        self.size
    }

    pub(super) fn bind_group(&self) -> &BindGroup {
        &self.bind_group
    }
}
