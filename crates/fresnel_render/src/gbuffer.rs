//! The G-buffer: what the world's sprites leave of each pixel of the frame (ADR 0042), which the passes after
//! them read instead of drawing the world again.

use fresnel_core::debug;
use fresnel_core::math::UVec2;
use wgpu::{
    Color, ColorTargetState, ColorWrites, CompareFunction, DepthBiasState, DepthStencilState,
    Device, Extent3d, LoadOp, Operations, RenderPassColorAttachment,
    RenderPassDepthStencilAttachment, StencilState, StoreOp, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureView, TextureViewDescriptor,
};

/// A color target of the G-buffer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GBufferTarget {
    /// Its name in graphics debuggers.
    label: &'static str,
    format: TextureFormat,
}

/// Color targets of the G-buffer.
pub(crate) const COLOR_TARGET_COUNT: usize = 4;

/// The G-buffer's color targets, in the order of the sprite shader's outputs (`GBufferColors` in
/// `shaders/sprites.wgsl`): their formats keep what packed sprites hold, in 4 bytes each (ADR 0042).
pub(crate) const COLOR_TARGETS: [GBufferTarget; COLOR_TARGET_COUNT] = [
    // Base color, sRGB-encoded as packed sprites hold it; alpha unused.
    GBufferTarget {
        label: "render.gbuffer.albedo",
        format: TextureFormat::Rgba8UnormSrgb,
    },
    // World-space normal in the octahedral mapping, 10 bits a value; blue and alpha unused.
    GBufferTarget {
        label: "render.gbuffer.normal",
        format: TextureFormat::Rgb10a2Unorm,
    },
    // Ambient occlusion, roughness, metallic; alpha unused.
    GBufferTarget {
        label: "render.gbuffer.orm",
        format: TextureFormat::Rgba8Unorm,
    },
    // Emitted light, linear, above 1 if need be (HDR).
    GBufferTarget {
        label: "render.gbuffer.emission",
        format: TextureFormat::Rg11b10Ufloat,
    },
];

/// The depth buffer's format: depth from 0 (nearest) to 1, a 32-bit float, which later passes can read.
pub(crate) const DEPTH_FORMAT: TextureFormat = TextureFormat::Depth32Float;
/// The depth the depth buffer starts each frame at: the farthest, where nothing was drawn.
pub(crate) const FAR_DEPTH: f32 = 1.0;

/// The G-buffer's textures, the window's size.
pub(crate) struct GBuffer {
    /// Physical pixels.
    size: UVec2,
    colors: [TextureView; COLOR_TARGET_COUNT],
    depth: TextureView,
}

impl GBuffer {
    /// A G-buffer of `size` physical pixels, a side of zero counting as one.
    pub(crate) fn new(device: &Device, size: UVec2) -> Self {
        let size = size.max(UVec2::ONE);
        debug!("G-buffer created at {}×{} px", size.x, size.y);
        Self {
            size,
            colors: COLOR_TARGETS.map(|target| create_target(device, size, target)),
            depth: create_target(
                device,
                size,
                GBufferTarget {
                    label: "render.gbuffer.depth",
                    format: DEPTH_FORMAT,
                },
            ),
        }
    }

    /// Follows the window to `size` physical pixels; returns whether the textures were made again, at the new
    /// size (what read them must bind them again).
    pub(crate) fn resize(&mut self, device: &Device, size: UVec2) -> bool {
        if size.max(UVec2::ONE) == self.size {
            return false;
        }
        *self = Self::new(device, size);
        true
    }

    /// The color targets, in the order of [`COLOR_TARGETS`].
    pub(crate) fn colors(&self) -> &[TextureView; COLOR_TARGET_COUNT] {
        &self.colors
    }

    /// The depth buffer.
    pub(crate) fn depth(&self) -> &TextureView {
        &self.depth
    }

    /// The color attachments of the pass filling the G-buffer: each target cleared to zero first.
    pub(crate) fn color_attachments(
        &self,
    ) -> [Option<RenderPassColorAttachment<'_>>; COLOR_TARGET_COUNT] {
        self.colors.each_ref().map(|view| {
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
            view: &self.depth,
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

/// A texture of `target`'s format, `size` pixels, drawn into then read.
fn create_target(device: &Device, size: UVec2, target: GBufferTarget) -> TextureView {
    device
        .create_texture(&TextureDescriptor {
            label: Some(target.label),
            size: Extent3d {
                width: size.x,
                height: size.y,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: target.format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&TextureViewDescriptor::default())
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
    fn a_pixel_takes_twenty_bytes_of_memory() {
        let bytes: u32 = COLOR_TARGETS
            .iter()
            .map(|target| target.format)
            .chain([DEPTH_FORMAT])
            .map(|format| format.block_copy_size(None).expect("one aspect"))
            .sum();
        assert_eq!(bytes, 20);
    }
}
