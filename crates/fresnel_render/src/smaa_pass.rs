//! SMAA 1x (Jimenez et al., "SMAA: Enhanced Subpixel Morphological Antialiasing", 2012): the frame's image
//! smoothed across its edges in three passes, into the surface: the edges found, the weights of their shapes, the
//! neighbors blended by them.

use fresnel_core::math::UVec2;
use wgpu::util::{DeviceExt, TextureDataOrder};
use wgpu::{
    BindGroup, BindGroupLayout, CommandEncoder, Device, Extent3d, Queue, RenderPass,
    RenderPipeline, Sampler, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureView, TextureViewDescriptor,
};

use crate::anti_aliasing_pass::{ANTI_ALIASING_PASS, IMAGE_BINDING};
use crate::gpu_timer::GpuTimer;
use crate::render_target::RenderTarget;
use crate::screen_pass::{
    ScreenPipeline, begin_screen_pass, draw_screen_triangle, sampled_bind_group, sampled_layout,
};

/// The SMAA shader: a triangle covering the screen, an entry point per pass.
const SHADER: &str = concat!(
    include_str!("shaders/screen_triangle.wgsl"),
    include_str!("shaders/filters.wgsl"),
    include_str!("shaders/dither.wgsl"),
    include_str!("shaders/smaa.wgsl")
);

/// Where the shader binds the edges, the area and search textures and the weights (`shaders/smaa.wgsl`), in group
/// 0, after the sampler and the image.
const EDGES_BINDING: u32 = 2;
const AREA_BINDING: u32 = 3;
const SEARCH_BINDING: u32 = 4;
const WEIGHTS_BINDING: u32 = 5;

/// The render passes of SMAA, recorded each frame in order, timed together as [`ANTI_ALIASING_PASS`].
pub(crate) const SMAA_PASS_COUNT: u32 = 3;

/// The edges the first pass finds: whether each pixel differs from the one at its left (red) and above (green).
const EDGES: RenderTarget = RenderTarget {
    label: "render.smaa.edges",
    format: TextureFormat::Rg8Unorm,
};

/// How much each neighbor covers each pixel, from the second pass.
const WEIGHTS: RenderTarget = RenderTarget {
    label: "render.smaa.weights",
    format: TextureFormat::Rgba8Unorm,
};

/// A texture of data precomputed by SMAA's reference implementation (`smaa/`, MIT license).
struct LookupTexture {
    label: &'static str,
    width: u32,
    height: u32,
    format: TextureFormat,
    bytes: &'static [u8],
}

/// The areas each shape of edge covers: 160×560 texels, two bytes each.
const AREA_TEXTURE: LookupTexture = LookupTexture {
    label: "render.smaa.area",
    width: 160,
    height: 560,
    format: TextureFormat::Rg8Unorm,
    bytes: include_bytes!("smaa/area.bin"),
};

/// How far the last step of a search went past an edge's end: 64×16 texels, one byte each.
const SEARCH_TEXTURE: LookupTexture = LookupTexture {
    label: "render.smaa.search",
    width: 64,
    height: 16,
    format: TextureFormat::R8Unorm,
    bytes: include_bytes!("smaa/search.bin"),
};

impl LookupTexture {
    /// The texture on the GPU, its data copied.
    fn upload(&self, device: &Device, queue: &Queue) -> TextureView {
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
}

/// A pass of SMAA: its pipeline and what its shader reads.
struct Step {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
}

impl Step {
    /// The pass of `fragment`, reading textures at `texture_bindings`, drawing into `format`.
    fn new(
        device: &Device,
        fragment: &str,
        texture_bindings: &[u32],
        format: TextureFormat,
    ) -> Self {
        let layout = sampled_layout(device, ANTI_ALIASING_PASS, texture_bindings);
        let pipeline = ScreenPipeline {
            label: ANTI_ALIASING_PASS,
            shader: SHADER,
            fragment,
            bind_groups: &[&layout],
            formats: &[format],
            blend: None,
        }
        .create(device);
        Self { pipeline, layout }
    }

    /// Records the pass drawing into `target` with `bound`, the `index`th of SMAA's passes; returns it.
    fn record<'encoder>(
        &self,
        encoder: &'encoder mut CommandEncoder,
        timer: &mut GpuTimer,
        target: &TextureView,
        bound: &BindGroup,
        index: usize,
    ) -> RenderPass<'encoder> {
        let mut pass = begin_screen_pass(
            encoder,
            ANTI_ALIASING_PASS,
            target,
            timer.span_pass(ANTI_ALIASING_PASS, index, SMAA_PASS_COUNT as usize),
        );
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bound, &[]);
        draw_screen_triangle(&mut pass);
        pass
    }
}

/// SMAA's textures at the image's size, and the bind groups of its passes.
pub(crate) struct SmaaTargets {
    edges: TextureView,
    weights: TextureView,
    detect_edges: BindGroup,
    blending_weights: BindGroup,
    blend_neighborhood: BindGroup,
}

/// SMAA's pipelines and lookup textures.
pub(crate) struct SmaaPass {
    detect_edges: Step,
    blending_weights: Step,
    blend_neighborhood: Step,
    area: TextureView,
    search: TextureView,
}

impl SmaaPass {
    /// The passes drawing into the surface, of `format`; copies the lookup textures to the GPU.
    pub(crate) fn new(device: &Device, queue: &Queue, format: TextureFormat) -> Self {
        Self {
            detect_edges: Step::new(device, "detect_edges", &[IMAGE_BINDING], EDGES.format),
            blending_weights: Step::new(
                device,
                "blending_weights",
                &[EDGES_BINDING, AREA_BINDING, SEARCH_BINDING],
                WEIGHTS.format,
            ),
            blend_neighborhood: Step::new(
                device,
                "blend_neighborhood",
                &[IMAGE_BINDING, WEIGHTS_BINDING],
                format,
            ),
            area: AREA_TEXTURE.upload(device, queue),
            search: SEARCH_TEXTURE.upload(device, queue),
        }
    }

    /// The textures smoothing `image`, `size` pixels, read through `sampler`.
    pub(crate) fn bind(
        &self,
        device: &Device,
        image: &TextureView,
        size: UVec2,
        sampler: &Sampler,
    ) -> SmaaTargets {
        let edges = EDGES.create(device, size);
        let weights = WEIGHTS.create(device, size);
        let bind = |step: &Step, textures: &[(u32, &TextureView)]| {
            sampled_bind_group(device, ANTI_ALIASING_PASS, &step.layout, sampler, textures)
        };
        SmaaTargets {
            detect_edges: bind(&self.detect_edges, &[(IMAGE_BINDING, image)]),
            blending_weights: bind(
                &self.blending_weights,
                &[
                    (EDGES_BINDING, &edges),
                    (AREA_BINDING, &self.area),
                    (SEARCH_BINDING, &self.search),
                ],
            ),
            blend_neighborhood: bind(
                &self.blend_neighborhood,
                &[(IMAGE_BINDING, image), (WEIGHTS_BINDING, &weights)],
            ),
            edges,
            weights,
        }
    }

    /// Records into `encoder` the passes smoothing the image of `targets` into `target`, timed together by
    /// `timer`; returns the last, for what is drawn over the image.
    pub(crate) fn record<'encoder>(
        &self,
        encoder: &'encoder mut CommandEncoder,
        timer: &mut GpuTimer,
        target: &TextureView,
        targets: &SmaaTargets,
    ) -> RenderPass<'encoder> {
        // Pixels on no edge are left as cleared: no edge, no weight.
        drop(
            self.detect_edges
                .record(encoder, timer, &targets.edges, &targets.detect_edges, 0),
        );
        drop(self.blending_weights.record(
            encoder,
            timer,
            &targets.weights,
            &targets.blending_weights,
            1,
        ));
        self.blend_neighborhood
            .record(encoder, timer, target, &targets.blend_neighborhood, 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shader_compiles() {
        assert_shader_is_valid(SHADER);
    }

    #[test]
    fn the_lookup_textures_hold_every_texel() {
        for texture in [AREA_TEXTURE, SEARCH_TEXTURE] {
            let texel = texture.format.block_copy_size(None).expect("one aspect");
            assert_eq!(
                texture.bytes.len(),
                (texture.width * texture.height * texel) as usize,
                "{}",
                texture.label
            );
        }
    }

    #[test]
    fn the_shader_reads_the_lookup_textures_at_their_size() {
        let shader = include_str!("shaders/smaa.wgsl");
        assert!(shader.contains("vec2<f32>(1.0 / 160.0, 1.0 / 560.0)"));
        assert!(shader.contains("SEARCH_PACKED_SIZE: vec2<f32> = vec2<f32>(64.0, 16.0)"));
    }
}
