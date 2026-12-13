//! Textures of precomputed data embedded in the engine, which shaders look values up in: SMAA's areas and searches,
//! the area lights' tables.

use wgpu::util::{DeviceExt, TextureDataOrder};
use wgpu::{
    Device, Extent3d, Queue, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureView, TextureViewDescriptor,
};

/// A texture of precomputed data: its texels, row by row.
pub(crate) struct LookupTexture {
    pub(crate) label: &'static str,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) format: TextureFormat,
    pub(crate) bytes: &'static [u8],
}

impl LookupTexture {
    /// The texture on the GPU, its data copied.
    pub(crate) fn upload(&self, device: &Device, queue: &Queue) -> TextureView {
        device
            .create_texture_with_data(
                queue,
                &TextureDescriptor {
                    label: Some(self.label),
                    size: Extent3d {
                        width: self.width,
                        height: self.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: self.format,
                    usage: TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                },
                TextureDataOrder::LayerMajor,
                self.bytes,
            )
            .create_view(&TextureViewDescriptor::default())
    }

    /// Fails unless its bytes hold exactly its texels.
    #[cfg(test)]
    pub(crate) fn assert_holds_every_texel(&self) {
        let texel = self.format.block_copy_size(None).expect("one aspect");
        assert_eq!(
            self.bytes.len(),
            (self.width * self.height * texel) as usize,
            "{}",
            self.label
        );
    }
}
