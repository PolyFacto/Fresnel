//! Textures the frame's passes draw into, then read: the G-buffer's, the light buffer.

use fresnel_core::math::UVec2;
use wgpu::{
    Device, Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureView, TextureViewDescriptor,
};

/// A texture a pass draws into and a later one reads, the window's size.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RenderTarget {
    /// Its name in graphics debuggers.
    pub(crate) label: &'static str,
    pub(crate) format: TextureFormat,
}

impl RenderTarget {
    /// A texture of the target's format, `size` pixels (at least one a side), drawn into then read.
    pub(crate) fn create(self, device: &Device, size: UVec2) -> TextureView {
        self.create_with_usage(device, size, TextureUsages::empty())
    }

    /// A texture of the target's format, `size` pixels (at least one a side), drawn into then read, and used as
    /// `usage` says too (copied from, for instance).
    pub(crate) fn create_with_usage(
        self,
        device: &Device,
        size: UVec2,
        usage: TextureUsages,
    ) -> TextureView {
        let size = size.max(UVec2::ONE);
        device
            .create_texture(&TextureDescriptor {
                label: Some(self.label),
                size: Extent3d {
                    width: size.x,
                    height: size.y,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: self.format,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&TextureViewDescriptor::default())
    }
}
