//! The textures of the [`Assets<Texture>`](fresnel_assets::Assets) resource on the GPU, bound by the sprite pass.

use fresnel_assets::{Assets, GpuImageFormat, Handle};
use fresnel_core::debug;
use wgpu::util::{DeviceExt, TextureDataOrder};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Device, Extent3d, FilterMode,
    MipmapFilterMode, Queue, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages,
    TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureView, TextureViewDescriptor, TextureViewDimension,
};

use crate::asset_mirror::{AssetMirror, Mirrored};
use crate::error::Error;
use crate::texture::{PixelFormat, Texture};
/// Side of the texture drawn in place of those that failed to load, in pixels, and of its squares.
const MISSING_SIDE_PX: u32 = 64;
const MISSING_SQUARE_PX: u32 = 8;
/// The two colors of its checkerboard, sRGB: a magenta no game uses, and black.
const MISSING_COLORS: [[u8; 4]; 2] = [[255, 0, 255, 255], [0, 0, 0, 255]];

/// Every texture of the [`Assets<Texture>`] resource on the GPU, each with the bind group plain sprites bind it
/// through (group 1). Textures that failed to load are drawn with a magenta and black checkerboard, so that
/// they show. A texture reloaded after its file changed replaces its copy, under the same handle.
pub(crate) struct GpuTextures {
    layout: BindGroupLayout,
    /// Blends the four nearest pixels of the two nearest levels, and stretches the edges beyond the texture.
    sampler: Sampler,
    copies: AssetMirror<Texture, GpuTexture>,
    /// Copies made so far: numbers each copy, so that what binds a texture knows when it was replaced.
    uploads: u64,
    /// The checkerboard drawn in place of textures that failed to load, with sharp squares.
    missing: BindGroup,
}

/// A texture on the GPU.
pub(crate) struct GpuTexture {
    /// What binds it with other textures (a page of packed sprites).
    pub(crate) view: TextureView,
    /// What binds it alone (plain sprites).
    pub(crate) bind_group: BindGroup,
    /// Which copy it is: a reload makes another, with a higher number.
    pub(crate) upload: u64,
}

/// What the GPU holds of a texture.
pub(crate) enum TextureState<'a> {
    /// Its copy.
    Ready(&'a GpuTexture),
    /// Nothing: it failed to load.
    Failed,
    /// Nothing yet: it is still loading.
    Loading,
    /// Nothing: no [`Assets<Texture>`] of the world gave this handle.
    Unknown,
}

/// What the sprite pass binds to draw with a texture.
pub(crate) enum TextureBinding<'a> {
    /// This bind group: the texture's, or the checkerboard if it failed to load.
    Ready(&'a BindGroup),
    /// Nothing yet: the texture is still loading.
    Loading,
    /// Nothing: no [`Assets<Texture>`] of the world gave this handle.
    Unknown,
}

impl GpuTextures {
    pub(crate) fn new(device: &Device, queue: &Queue) -> Self {
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("render.texture"),
            entries: &[texture_entry(TEXTURE_BINDING), sampler_entry()],
        });
        let sampler = create_sampler(device, FilterMode::Linear);
        let missing = upload_texture(
            device,
            queue,
            &layout,
            &create_sampler(device, FilterMode::Nearest),
            &missing_texture().expect("the checkerboard's size is valid"),
        );
        Self {
            layout,
            sampler,
            copies: AssetMirror::default(),
            uploads: 0,
            missing,
        }
    }

    /// How pipelines declare a texture: their group 1.
    pub(crate) fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    /// The sampler textures are read through: it blends the four nearest pixels of the two nearest levels.
    pub(crate) fn sampler(&self) -> &Sampler {
        &self.sampler
    }

    /// The bind group of the checkerboard drawn in place of textures that failed to load.
    pub(crate) fn missing(&self) -> &BindGroup {
        &self.missing
    }

    /// Copies the textures of `textures` that became ready or were reloaded since the previous call to the GPU,
    /// and draws those that failed with the checkerboard.
    pub(crate) fn update(&mut self, device: &Device, queue: &Queue, textures: &Assets<Texture>) {
        let (layout, sampler, uploads) = (&self.layout, &self.sampler, &mut self.uploads);
        self.copies.update(textures, |handle, texture| {
            debug!(
                "texture {} copied to the GPU: {}×{} px in {} level(s), {:?}, {} bytes",
                handle.index(),
                texture.width(),
                texture.height(),
                texture.levels(),
                gpu_format(texture.format()),
                texture.bytes().len()
            );
            *uploads += 1;
            let view = create_texture(device, queue, texture);
            GpuTexture {
                bind_group: create_bind_group(device, layout, sampler, &view),
                view,
                upload: *uploads,
            }
        });
    }

    /// What the GPU holds of the texture of `handle`.
    pub(crate) fn get(&self, handle: Handle<Texture>) -> TextureState<'_> {
        match self.copies.get(handle) {
            Some(Mirrored::Ready(texture)) => TextureState::Ready(texture),
            Some(Mirrored::Failed) => TextureState::Failed,
            Some(Mirrored::Waiting) => TextureState::Loading,
            None => TextureState::Unknown,
        }
    }

    /// What the sprite pass binds to draw with the texture of `handle`.
    pub(crate) fn binding(&self, handle: Handle<Texture>) -> TextureBinding<'_> {
        match self.get(handle) {
            TextureState::Ready(texture) => TextureBinding::Ready(&texture.bind_group),
            TextureState::Failed => TextureBinding::Ready(&self.missing),
            TextureState::Loading => TextureBinding::Loading,
            TextureState::Unknown => TextureBinding::Unknown,
        }
    }
}

/// Where a sprite's texture, its albedo for packed sprites, is bound in group 1 (`shaders/sprites.wgsl`).
pub(crate) const TEXTURE_BINDING: u32 = 0;
/// Where the sampler textures are read through is bound in group 1 (`shaders/sprites.wgsl`).
const SAMPLER_BINDING: u32 = 1;

/// How a fragment shader declares a texture of sprites at `binding`: 2D, filterable.
pub(crate) fn texture_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

/// How a fragment shader declares the sampler textures are read through, at [`SAMPLER_BINDING`].
pub(crate) fn sampler_entry() -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding: SAMPLER_BINDING,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    }
}

/// The bind group entry of `sampler`, at [`SAMPLER_BINDING`].
pub(crate) fn sampler_binding(sampler: &Sampler) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding: SAMPLER_BINDING,
        resource: BindingResource::Sampler(sampler),
    }
}

/// The GPU's format for pixels stored in `format`. Colors sRGB-encoded are decoded to linear values when shaders
/// read them; block-compressed formats are decoded by the GPU as it reads them, which needs the device's
/// `TEXTURE_COMPRESSION_BC` feature ([`Gpu::open`](crate::gpu::Gpu::open)).
fn gpu_format(format: PixelFormat) -> TextureFormat {
    match format {
        PixelFormat::Rgba8Srgb => TextureFormat::Rgba8UnormSrgb,
        PixelFormat::Gpu(GpuImageFormat::Bc7Srgb) => TextureFormat::Bc7RgbaUnormSrgb,
        PixelFormat::Gpu(GpuImageFormat::Bc7) => TextureFormat::Bc7RgbaUnorm,
        PixelFormat::Gpu(GpuImageFormat::Bc4) => TextureFormat::Bc4RUnorm,
        PixelFormat::Gpu(GpuImageFormat::Rg8) => TextureFormat::Rg8Unorm,
        PixelFormat::Gpu(GpuImageFormat::Rgba8Srgb) => TextureFormat::Rgba8UnormSrgb,
        PixelFormat::Gpu(GpuImageFormat::Rgba8) => TextureFormat::Rgba8Unorm,
    }
}

/// The checkerboard drawn in place of textures that failed to load.
fn missing_texture() -> Result<Texture, Error> {
    Texture::from_fn(MISSING_SIDE_PX, MISSING_SIDE_PX, |x, y| {
        MISSING_COLORS[((x / MISSING_SQUARE_PX + y / MISSING_SQUARE_PX) % 2) as usize]
    })
}

/// A sampler that stretches the edges beyond the texture, and fills the gaps between pixels with `filter`:
/// [`FilterMode::Linear`] blends the four nearest pixels of the two nearest mipmap levels (trilinear filtering),
/// [`FilterMode::Nearest`] takes the nearest pixel of the nearest level.
pub(crate) fn create_sampler(device: &Device, filter: FilterMode) -> Sampler {
    let mipmap_filter = match filter {
        FilterMode::Linear => MipmapFilterMode::Linear,
        FilterMode::Nearest => MipmapFilterMode::Nearest,
    };
    device.create_sampler(&SamplerDescriptor {
        label: Some("render.texture"),
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter,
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
    create_bind_group(
        device,
        layout,
        sampler,
        &create_texture(device, queue, texture),
    )
}

/// Copies `texture` to the GPU; returns its view.
fn create_texture(device: &Device, queue: &Queue, texture: &Texture) -> TextureView {
    let gpu_texture = device.create_texture_with_data(
        queue,
        &TextureDescriptor {
            label: Some("render.texture"),
            size: Extent3d {
                width: texture.width(),
                height: texture.height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: texture.levels(),
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: gpu_format(texture.format()),
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
        TextureDataOrder::LayerMajor,
        texture.bytes(),
    );
    gpu_texture.create_view(&TextureViewDescriptor::default())
}

/// The bind group giving `view`, sampled by `sampler`, to pipelines declaring `layout` (a
/// [`GpuTextures::layout`]).
pub(crate) fn create_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    sampler: &Sampler,
    view: &TextureView,
) -> BindGroup {
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("render.texture"),
        layout,
        entries: &[
            BindGroupEntry {
                binding: TEXTURE_BINDING,
                resource: BindingResource::TextureView(view),
            },
            sampler_binding(sampler),
        ],
    })
}
