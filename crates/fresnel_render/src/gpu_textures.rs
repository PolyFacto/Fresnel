//! The textures of the [`Assets<Texture>`](fresnel_assets::Assets) resource on the GPU, bound by the sprite pass.

use fresnel_assets::{Assets, Handle, LoadState};
use fresnel_core::debug;
use wgpu::util::{DeviceExt, TextureDataOrder};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Device, Extent3d, FilterMode, Queue,
    Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureViewDescriptor,
    TextureViewDimension,
};

use crate::error::Error;
use crate::texture::Texture;

/// Pixel format of the textures: four 8-bit channels, colors sRGB-encoded, which the GPU decodes to linear
/// values when shaders read them.
const FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;
/// Side of the texture drawn in place of those that failed to load, in pixels, and of its squares.
const MISSING_SIDE_PX: u32 = 64;
const MISSING_SQUARE_PX: u32 = 8;
/// The two colors of its checkerboard, sRGB: a magenta no game uses, and black.
const MISSING_COLORS: [[u8; 4]; 2] = [[255, 0, 255, 255], [0, 0, 0, 255]];

/// Every texture of the [`Assets<Texture>`] resource on the GPU, each with the bind group the sprite pass binds
/// it through (group 1). Textures that failed to load are drawn with a magenta and black checkerboard, so that
/// they show. A texture reloaded after its file changed replaces its copy, under the same handle.
pub(crate) struct GpuTextures {
    layout: BindGroupLayout,
    /// Blends the four nearest pixels, and stretches the edges beyond the texture.
    sampler: Sampler,
    /// By handle index.
    slots: Vec<GpuSlot>,
    /// The first slot still waiting: every slot before it is settled.
    first_waiting: usize,
    /// How many entries of [`Assets::reloaded`] were copied to the GPU already.
    reloads_seen: usize,
    /// The checkerboard drawn in place of textures that failed to load, with sharp squares.
    missing: BindGroup,
}

/// A texture of the [`Assets<Texture>`] resource, on the GPU or not yet.
enum GpuSlot {
    /// Still loading.
    Waiting,
    /// Copied to the GPU.
    Ready(BindGroup),
    /// Failed to load: drawn with the checkerboard.
    Missing,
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
            slots: Vec::new(),
            first_waiting: 0,
            reloads_seen: 0,
            missing,
        }
    }

    /// How pipelines declare a texture: their group 1.
    pub(crate) fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    /// Copies the textures of `textures` that became ready or were reloaded since the previous call to the GPU,
    /// and draws those that failed with the checkerboard.
    pub(crate) fn update(&mut self, device: &Device, queue: &Queue, textures: &Assets<Texture>) {
        self.add_settled(device, queue, textures);
        let reloaded = textures.reloaded();
        for &handle in reloaded.get(self.reloads_seen..).unwrap_or_default() {
            if let Some(texture) = textures.get(handle) {
                self.slots[handle.index() as usize] =
                    GpuSlot::Ready(self.upload(device, queue, handle, texture));
            }
        }
        self.reloads_seen = reloaded.len();
    }

    /// Copies the textures of `textures` that became ready since the previous call to the GPU, and draws those
    /// that failed with the checkerboard.
    fn add_settled(&mut self, device: &Device, queue: &Queue, textures: &Assets<Texture>) {
        for handle in textures.handles().skip(self.first_waiting) {
            let index = handle.index() as usize;
            if index == self.slots.len() {
                self.slots.push(GpuSlot::Waiting);
            }
            if !matches!(self.slots[index], GpuSlot::Waiting) {
                continue;
            }
            if let Some(texture) = textures.get(handle) {
                self.slots[index] = GpuSlot::Ready(self.upload(device, queue, handle, texture));
            } else if textures.state(handle) == Some(LoadState::Failed) {
                self.slots[index] = GpuSlot::Missing;
            }
        }
        while matches!(
            self.slots.get(self.first_waiting),
            Some(GpuSlot::Ready(_) | GpuSlot::Missing)
        ) {
            self.first_waiting += 1;
        }
    }

    /// Copies `texture`, of `handle`, to the GPU; returns its bind group.
    fn upload(
        &self,
        device: &Device,
        queue: &Queue,
        handle: Handle<Texture>,
        texture: &Texture,
    ) -> BindGroup {
        debug!(
            "texture {} copied to the GPU: {}×{} px",
            handle.index(),
            texture.width(),
            texture.height()
        );
        upload_texture(device, queue, &self.layout, &self.sampler, texture)
    }

    /// What the sprite pass binds to draw with the texture of `handle`.
    pub(crate) fn binding(&self, handle: Handle<Texture>) -> TextureBinding<'_> {
        match self.slots.get(handle.index() as usize) {
            Some(GpuSlot::Ready(bind_group)) => TextureBinding::Ready(bind_group),
            Some(GpuSlot::Missing) => TextureBinding::Ready(&self.missing),
            Some(GpuSlot::Waiting) => TextureBinding::Loading,
            None => TextureBinding::Unknown,
        }
    }
}

/// The checkerboard drawn in place of textures that failed to load.
fn missing_texture() -> Result<Texture, Error> {
    Texture::from_fn(MISSING_SIDE_PX, MISSING_SIDE_PX, |x, y| {
        MISSING_COLORS[((x / MISSING_SQUARE_PX + y / MISSING_SQUARE_PX) % 2) as usize]
    })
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
