//! SMAA 1x (Jimenez et al., "SMAA: Enhanced Subpixel Morphological Antialiasing", 2012): the frame's image
//! smoothed across its edges in three passes, into the surface: the edges found, the weights of their shapes, the
//! neighbors blended by them.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BindGroupLayout, CommandEncoder, Device, Queue, RenderPass, RenderPipeline, Sampler,
    TextureFormat, TextureView,
};

use crate::anti_aliasing_pass::{ANTI_ALIASING_PASS, FILM_GRAIN_GROUP, IMAGE_BINDING};
use crate::film_grain::FilmGrain;
use crate::gpu_timer::GpuTimer;
use crate::lookup_texture::LookupTexture;
use crate::render_target::RenderTarget;
use crate::screen_pass::{
    ScreenPipeline, begin_screen_pass, draw_screen_triangle, sampled_bind_group, sampled_layout,
};

/// The SMAA shader: a triangle covering the screen, an entry point per pass.
const SHADER: &str = concat!(
    include_str!("shaders/screen_triangle.wgsl"),
    include_str!("shaders/filters.wgsl"),
    include_str!("shaders/dither.wgsl"),
    include_str!("shaders/film_grain.wgsl"),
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

/// The areas each shape of edge covers: 160×560 texels, two bytes each, precomputed by SMAA's reference
/// implementation (`smaa/`, MIT license).
const AREA_TEXTURE: LookupTexture = LookupTexture {
    label: "render.smaa.area",
    width: 160,
    height: 560,
    format: TextureFormat::Rg8Unorm,
    bytes: include_bytes!("smaa/area.bin"),
};

/// How far the last step of a search went past an edge's end: 64×16 texels, one byte each, precomputed by SMAA's
/// reference implementation.
const SEARCH_TEXTURE: LookupTexture = LookupTexture {
    label: "render.smaa.search",
    width: 64,
    height: 16,
    format: TextureFormat::R8Unorm,
    bytes: include_bytes!("smaa/search.bin"),
};

/// A pass of SMAA: its pipeline and what its shader reads.
struct Step {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
}

impl Step {
    /// The pass of `fragment`, reading textures at `texture_bindings`, and the film grain if it has its layout,
    /// drawing into `format`.
    fn new(
        device: &Device,
        fragment: &str,
        (texture_bindings, film_grain): (&[u32], Option<&BindGroupLayout>),
        format: TextureFormat,
    ) -> Self {
        let layout = sampled_layout(device, ANTI_ALIASING_PASS, texture_bindings);
        let bind_groups: Vec<&BindGroupLayout> =
            std::iter::once(&layout).chain(film_grain).collect();
        let pipeline = ScreenPipeline {
            label: ANTI_ALIASING_PASS,
            shader: SHADER,
            fragment,
            bind_groups: &bind_groups,
            formats: &[format],
            blend: None,
        }
        .create(device);
        Self { pipeline, layout }
    }

    /// Records the pass drawing into `target` with `bound`, and the film grain's group if it reads it, the
    /// `index`th of SMAA's passes; returns it.
    fn record<'encoder>(
        &self,
        encoder: &'encoder mut CommandEncoder,
        timer: &mut GpuTimer,
        (target, film_grain): (&TextureView, Option<&FilmGrain>),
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
        if let Some(film_grain) = film_grain {
            pass.set_bind_group(FILM_GRAIN_GROUP, film_grain.bind_group(), &[]);
        }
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
    /// The passes drawing into the surface, of `format`, the last with the `film_grain`; copies the lookup
    /// textures to the GPU.
    pub(crate) fn new(
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        film_grain: &FilmGrain,
    ) -> Self {
        Self {
            detect_edges: Step::new(
                device,
                "detect_edges",
                (&[IMAGE_BINDING], None),
                EDGES.format,
            ),
            blending_weights: Step::new(
                device,
                "blending_weights",
                (&[EDGES_BINDING, AREA_BINDING, SEARCH_BINDING], None),
                WEIGHTS.format,
            ),
            blend_neighborhood: Step::new(
                device,
                "blend_neighborhood",
                (&[IMAGE_BINDING, WEIGHTS_BINDING], Some(film_grain.layout())),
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

    /// Records into `encoder` the passes smoothing the image of `targets` into `target`, the last adding the
    /// `film_grain`, timed together by `timer`; returns the last, for what is drawn over the image.
    pub(crate) fn record<'encoder>(
        &self,
        encoder: &'encoder mut CommandEncoder,
        timer: &mut GpuTimer,
        (target, film_grain): (&TextureView, &FilmGrain),
        targets: &SmaaTargets,
    ) -> RenderPass<'encoder> {
        // Pixels on no edge are left as cleared: no edge, no weight.
        drop(self.detect_edges.record(
            encoder,
            timer,
            (&targets.edges, None),
            &targets.detect_edges,
            0,
        ));
        drop(self.blending_weights.record(
            encoder,
            timer,
            (&targets.weights, None),
            &targets.blending_weights,
            1,
        ));
        self.blend_neighborhood.record(
            encoder,
            timer,
            (target, Some(film_grain)),
            &targets.blend_neighborhood,
            2,
        )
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
    fn the_grain_is_bound_where_the_shader_reads_it() {
        assert!(include_str!("shaders/smaa.wgsl").contains(&format!(
            "const FILM_GRAIN_GROUP: u32 = {FILM_GRAIN_GROUP}u;"
        )));
    }

    #[test]
    fn the_lookup_textures_hold_every_texel() {
        for texture in [AREA_TEXTURE, SEARCH_TEXTURE] {
            texture.assert_holds_every_texel();
        }
    }

    #[test]
    fn the_shader_reads_the_lookup_textures_at_their_size() {
        let shader = include_str!("shaders/smaa.wgsl");
        assert!(shader.contains("vec2<f32>(1.0 / 160.0, 1.0 / 560.0)"));
        assert!(shader.contains("SEARCH_PACKED_SIZE: vec2<f32> = vec2<f32>(64.0, 16.0)"));
    }
}
