//! The G-buffer: what the world's sprites leave of each pixel of the frame (ADR 0042), which the passes after
//! them read instead of drawing the world again.

use fresnel_core::debug;
use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Color, ColorTargetState, ColorWrites,
    CompareFunction, DepthBiasState, DepthStencilState, Device, LoadOp, Operations,
    RenderPassColorAttachment, RenderPassDepthStencilAttachment, ShaderStages, StencilState,
    StoreOp, TextureFormat, TextureSampleType, TextureView, TextureViewDimension,
};

use crate::render_target::RenderTarget;

/// Color targets of the G-buffer.
pub(crate) const COLOR_TARGET_COUNT: usize = 4;

/// The G-buffer's color targets, in the order of the sprite shader's outputs (`GBufferColors` in
/// `shaders/sprites.wgsl`): their formats keep what packed sprites hold, in 4 bytes each (ADR 0042).
pub(crate) const COLOR_TARGETS: [RenderTarget; COLOR_TARGET_COUNT] = [
    // Base color, sRGB-encoded as packed sprites hold it; alpha unused.
    RenderTarget {
        label: "render.gbuffer.albedo",
        format: TextureFormat::Rgba8UnormSrgb,
    },
    // World-space normal in the octahedral mapping; then how far the pixel moved on the screen since the previous
    // frame, in fractions of the screen, where the temporal anti-aliasing finds what it showed then. Half floats:
    // finer than 10 bits a value for the normal, and the motion needs a sign.
    RenderTarget {
        label: "render.gbuffer.normal_motion",
        format: TextureFormat::Rgba16Float,
    },
    // Ambient occlusion, roughness, metallic; the thickness of what the pixel shows in alpha, for the shadows
    // (`shaders/thickness.wgsl`).
    RenderTarget {
        label: "render.gbuffer.orm",
        format: TextureFormat::Rgba8Unorm,
    },
    // Emitted light, linear, in candelas per square meter (ADR 0043).
    RenderTarget {
        label: "render.gbuffer.emission",
        format: TextureFormat::Rg11b10Ufloat,
    },
];

/// The depth buffer: depth from 0 (nearest) to 1, a 32-bit float, which later passes can read.
const DEPTH_TARGET: RenderTarget = RenderTarget {
    label: "render.gbuffer.depth",
    format: DEPTH_FORMAT,
};

/// The depth buffer's format.
pub(crate) const DEPTH_FORMAT: TextureFormat = TextureFormat::Depth32Float;
/// The depth the depth buffer starts each frame at: the farthest, where nothing was drawn.
pub(crate) const FAR_DEPTH: f32 = 1.0;

/// Where passes reading the G-buffer bind it (`shaders/gbuffer.wgsl`): the color targets, then the depth.
pub(crate) const GBUFFER_GROUP: u32 = 1;
/// Binding of the depth buffer in [`GBUFFER_GROUP`], after the color targets.
const DEPTH_BINDING: u32 = COLOR_TARGET_COUNT as u32;

/// The G-buffer's textures, the window's size, and how the passes after the sprites read them.
pub(crate) struct GBuffer {
    /// Physical pixels.
    size: UVec2,
    /// How shaders declare the textures they read: kept across sizes, so that pipelines stay valid.
    layout: BindGroupLayout,
    textures: Textures,
}

/// The G-buffer's textures at one size.
struct Textures {
    colors: [TextureView; COLOR_TARGET_COUNT],
    depth: TextureView,
    /// The textures, to bind as [`GBUFFER_GROUP`].
    bind_group: BindGroup,
}

impl Textures {
    /// The textures at `size` physical pixels, bound through `layout`.
    fn new(device: &Device, layout: &BindGroupLayout, size: UVec2) -> Self {
        let colors = COLOR_TARGETS.map(|target| target.create(device, size));
        let depth = DEPTH_TARGET.create(device, size);
        let bind_group = create_bind_group(device, layout, &colors, &depth);
        debug!("G-buffer created at {}×{} px", size.x, size.y);
        Self {
            colors,
            depth,
            bind_group,
        }
    }
}

impl GBuffer {
    /// A G-buffer of `size` physical pixels, a side of zero counting as one.
    pub(crate) fn new(device: &Device, size: UVec2) -> Self {
        let layout = create_layout(device);
        let size = size.max(UVec2::ONE);
        let textures = Textures::new(device, &layout, size);
        Self {
            size,
            layout,
            textures,
        }
    }

    /// Makes the textures again at `size` physical pixels, the window's new size, with their bind group.
    pub(crate) fn resize(&mut self, device: &Device, size: UVec2) {
        self.size = size.max(UVec2::ONE);
        self.textures = Textures::new(device, &self.layout, self.size);
    }

    /// Physical pixels.
    pub(crate) fn size(&self) -> UVec2 {
        self.size
    }

    /// How shaders reading the G-buffer declare it: their group [`GBUFFER_GROUP`].
    pub(crate) fn layout(&self) -> &BindGroupLayout {
        &self.layout
    }

    /// The depth buffer, for passes that read it along with textures of their own.
    pub(crate) fn depth(&self) -> &TextureView {
        &self.textures.depth
    }

    /// The G-buffer's textures, to bind as group [`GBUFFER_GROUP`] of the passes reading it.
    pub(crate) fn bind_group(&self) -> &BindGroup {
        &self.textures.bind_group
    }

    /// The color attachments of the pass filling the G-buffer: each target cleared to zero first.
    pub(crate) fn color_attachments(
        &self,
    ) -> [Option<RenderPassColorAttachment<'_>>; COLOR_TARGET_COUNT] {
        self.textures.colors.each_ref().map(|view| {
            Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })
        })
    }

    /// The depth attachment of the pass filling the G-buffer, cleared to [`FAR_DEPTH`] first.
    pub(crate) fn depth_attachment(&self) -> RenderPassDepthStencilAttachment<'_> {
        RenderPassDepthStencilAttachment {
            view: &self.textures.depth,
            depth_ops: Some(Operations {
                load: LoadOp::Clear(FAR_DEPTH),
                store: StoreOp::Store,
            }),
            stencil_ops: None,
        }
    }
}

/// How pipelines filling the G-buffer write its color targets: replacing what was there.
pub(crate) fn color_target_states() -> [Option<ColorTargetState>; COLOR_TARGET_COUNT] {
    COLOR_TARGETS.map(|target| {
        Some(ColorTargetState {
            format: target.format,
            blend: None,
            write_mask: ColorWrites::ALL,
        })
    })
}

/// How pipelines filling the G-buffer test and write its depth: a pixel nearer than what is there replaces it.
pub(crate) fn depth_stencil_state() -> DepthStencilState {
    DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(CompareFunction::Less),
        stencil: StencilState::default(),
        bias: DepthBiasState::default(),
    }
}

/// How shaders read the G-buffer (`shaders/gbuffer.wgsl`): each texture by its texels, the color targets first,
/// then the depth.
fn create_layout(device: &Device) -> BindGroupLayout {
    let texture = |binding, sample_type| BindGroupLayoutEntry {
        binding,
        // The light culling's compute shader reads the depth.
        visibility: ShaderStages::FRAGMENT | ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let colors = (0..DEPTH_BINDING)
        .map(|binding| texture(binding, TextureSampleType::Float { filterable: false }));
    let entries: Vec<BindGroupLayoutEntry> = colors
        .chain([texture(DEPTH_BINDING, TextureSampleType::Depth)])
        .collect();
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("render.gbuffer"),
        entries: &entries,
    })
}

/// The bind group giving `colors` and `depth` to shaders reading the G-buffer.
fn create_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    colors: &[TextureView; COLOR_TARGET_COUNT],
    depth: &TextureView,
) -> BindGroup {
    let entries: Vec<BindGroupEntry> = colors
        .iter()
        .chain([depth])
        .zip(0..)
        .map(|(view, binding)| BindGroupEntry {
            binding,
            resource: BindingResource::TextureView(view),
        })
        .collect();
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("render.gbuffer"),
        layout,
        entries: &entries,
    })
}

#[cfg(test)]
mod tests {
    use wgpu::Limits;

    use super::*;

    /// Bytes a pixel of `format` counts for as a render target, alignment included: more than in memory for
    /// some formats.
    fn target_bytes(format: TextureFormat) -> u32 {
        format
            .target_pixel_byte_cost()
            .expect("a format a pass can draw into")
    }

    #[test]
    fn the_color_targets_fit_what_every_gpu_draws_into_at_once() {
        let limits = Limits::default();
        assert!(COLOR_TARGET_COUNT as u32 <= limits.max_color_attachments);
        let bytes: u32 = COLOR_TARGETS
            .iter()
            .map(|target| target_bytes(target.format))
            .sum();
        assert!(bytes <= limits.max_color_attachment_bytes_per_sample);
    }

    #[test]
    fn a_pixel_takes_twenty_four_bytes_of_memory() {
        let bytes: u32 = COLOR_TARGETS
            .iter()
            .chain([&DEPTH_TARGET])
            .map(|target| target.format)
            .map(|format| format.block_copy_size(None).expect("one aspect"))
            .sum();
        assert_eq!(bytes, 24);
    }
}
