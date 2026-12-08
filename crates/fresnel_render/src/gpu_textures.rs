//! The textures of the [`Textures`](crate::Textures) resource on the GPU, bound by the sprite pass.

use fresnel_core::debug;
use wgpu::util::{DeviceExt, TextureDataOrder};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Device, Extent3d, FilterMode, Queue,
    Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureViewDescriptor,
    TextureViewDimension,
};

use crate::texture::{Texture, TextureId, Textures};

/// Pixel format of the textures: four 8-bit channels, colors sRGB-encoded, which the GPU decodes to linear
/// values when shaders read them.
const FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

/// Every texture copied to the GPU so far, each with the bind group the sprite pass binds it through (group 1).
pub(crate) struct GpuTextures {
    layout: BindGroupLayout,
    /// Blends the four nearest pixels, and stretches the edges beyond the texture.
    sampler: Sampler,
    /// One per texture, by [`TextureId::index`].
    bind_groups: Vec<BindGroup>,
}

impl GpuTextures {
    pub(crate) fn new(device: &Device) -> Self {
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("render.texture"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = create_sampler(device, FilterMode::Linear);
        Self {
            layout,
            sampler,
            bind_groups: Vec::new(),
        }
    }

    /// How pipelines declare a texture: their group 1.
    pub(crate) fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    /// Copies the textures added to `textures` since the previous call to the GPU.
    pub(crate) fn update(&mut self, device: &Device, queue: &Queue, textures: &Textures) {
        for texture in textures.added_since(self.bind_groups.len()) {
            debug!(
                "texture {} copied to the GPU: {}×{} px",
                self.bind_groups.len(),
                texture.width(),
                texture.height()
            );
            let bind_group = upload_texture(device, queue, &self.layout, &self.sampler, texture);
            self.bind_groups.push(bind_group);
        }
    }

    /// The bind group of the texture `id`, or `None` if it was never copied to the GPU (a [`TextureId`] from
    /// another [`Textures`] resource).
    pub(crate) fn bind_group(&self, id: TextureId) -> Option<&BindGroup> {
        self.bind_groups.get(id.index() as usize)
    }
}

/// A sampler that stretches the edges beyond the texture, and fills the gaps between pixels with `filter`:
/// [`FilterMode::Linear`] blends the four nearest pixels, [`FilterMode::Nearest`] takes the nearest one.
pub(crate) fn create_sampler(device: &Device, filter: FilterMode) -> Sampler {
    device.create_sampler(&SamplerDescriptor {
        label: Some("render.texture"),
        mag_filter: filter,
        min_filter: filter,
        ..SamplerDescriptor::default()
    })
}

/// Copies `texture` to the GPU; returns the bind group that gives it, sampled by `sampler`, to pipelines
/// declaring `layout` (a [`GpuTextures::layout`]).
pub(crate) fn upload_texture(
    device: &Device,
    queue: &Queue,
    layout: &BindGroupLayout,
    sampler: &Sampler,
    texture: &Texture,
) -> BindGroup {
    let gpu_texture = device.create_texture_with_data(
        queue,
        &TextureDescriptor {
            label: Some("render.texture"),
            size: Extent3d {
                width: texture.width(),
                height: texture.height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: FORMAT,
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
        TextureDataOrder::LayerMajor,
        texture.bytes(),
    );
    let view = gpu_texture.create_view(&TextureViewDescriptor::default());
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("render.texture"),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(&view),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Sampler(sampler),
            },
        ],
    })
}
