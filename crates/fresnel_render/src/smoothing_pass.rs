//! Edge anti-aliasing in one pass: FXAA (Lottes, 2009), or from coverage, reading where the G-buffer records
//! sprites' edges; the frame's image smoothed into the surface.

use wgpu::{
    BindGroup, BindGroupLayout, CommandEncoder, Device, RenderPass, RenderPipeline, Sampler,
    TextureFormat, TextureView,
};

use crate::anti_aliasing_pass::{ANTI_ALIASING_PASS, IMAGE_BINDING};
use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_timer::GpuTimer;
use crate::screen_pass::{
    FRAGMENT_MAIN, ScreenPipeline, begin_screen_pass, draw_screen_triangle, sampled_bind_group,
    sampled_layout,
};

/// The FXAA shader: a triangle covering the screen, reading the image through a sampler.
pub(crate) const FXAA_SHADER: &str = concat!(
    include_str!("shaders/screen_triangle.wgsl"),
    include_str!("shaders/filters.wgsl"),
    include_str!("shaders/dither.wgsl"),
    include_str!("shaders/fxaa.wgsl")
);

/// The shader smoothing from coverage: a triangle covering the screen, reading the image and the G-buffer.
pub(crate) const COVERAGE_SHADER: &str = concat!(
    include_str!("shaders/screen_triangle.wgsl"),
    include_str!("shaders/octahedral.wgsl"),
    include_str!("shaders/gbuffer.wgsl"),
    include_str!("shaders/dither.wgsl"),
    include_str!("shaders/edge_offsets.wgsl"),
    include_str!("shaders/coverage.wgsl")
);

/// A one-pass method's pipeline, how it reads the image, and whether it reads the G-buffer too.
pub(crate) struct SmoothingPass {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    reads_gbuffer: bool,
}

impl SmoothingPass {
    /// The pass of `shader` drawing into the surface, of `format`; reading the G-buffer, as group
    /// [`GBUFFER_GROUP`], if `gbuffer` is given.
    pub(crate) fn new(
        device: &Device,
        format: TextureFormat,
        shader: &str,
        gbuffer: Option<&GBuffer>,
    ) -> Self {
        let layout = sampled_layout(device, ANTI_ALIASING_PASS, &[IMAGE_BINDING]);
        let bind_groups: Vec<&BindGroupLayout> = [&layout]
            .into_iter()
            .chain(gbuffer.map(GBuffer::layout))
            .collect();
        let pipeline = ScreenPipeline {
            label: ANTI_ALIASING_PASS,
            shader,
            fragment: FRAGMENT_MAIN,
            bind_groups: &bind_groups,
            format,
            blend: None,
        }
        .create(device);
        Self {
            pipeline,
            layout,
            reads_gbuffer: gbuffer.is_some(),
        }
    }

    /// The bind group reading `image` through `sampler`.
    pub(crate) fn bind(
        &self,
        device: &Device,
        image: &TextureView,
        sampler: &Sampler,
    ) -> BindGroup {
        sampled_bind_group(
            device,
            ANTI_ALIASING_PASS,
            &self.layout,
            sampler,
            &[(IMAGE_BINDING, image)],
        )
    }

    /// Records into `encoder` the pass smoothing the image `bound` reads into `target`, with `gbuffer` if it reads
    /// it, timed by `timer`; returns it, for what is drawn over the image.
    pub(crate) fn record<'encoder>(
        &self,
        encoder: &'encoder mut CommandEncoder,
        timer: &mut GpuTimer,
        target: &TextureView,
        bound: &BindGroup,
        gbuffer: &GBuffer,
    ) -> RenderPass<'encoder> {
        let mut pass = begin_screen_pass(
            encoder,
            ANTI_ALIASING_PASS,
            target,
            timer.pass(ANTI_ALIASING_PASS),
        );
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bound, &[]);
        if self.reads_gbuffer {
            pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
        }
        draw_screen_triangle(&mut pass);
        pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn fxaa_shader_compiles() {
        assert_shader_is_valid(FXAA_SHADER);
    }

    #[test]
    fn coverage_shader_compiles() {
        assert_shader_is_valid(COVERAGE_SHADER);
    }
}
