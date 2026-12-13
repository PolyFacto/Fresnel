//! FXAA (Lottes, 2009): the frame's image smoothed along its edges in one pass, into the surface.

use wgpu::{
    BindGroup, BindGroupLayout, CommandEncoder, Device, RenderPass, RenderPipeline, Sampler,
    TextureFormat, TextureView,
};

use crate::anti_aliasing_pass::{ANTI_ALIASING_PASS, FILM_GRAIN_GROUP, IMAGE_BINDING};
use crate::film_grain::FilmGrain;
use crate::gpu_timer::GpuTimer;
use crate::screen_pass::{
    FRAGMENT_MAIN, ScreenPipeline, begin_screen_pass, draw_screen_triangle, sampled_bind_group,
    sampled_layout,
};

/// The FXAA shader: a triangle covering the screen, reading the image through a sampler.
const SHADER: &str = concat!(
    include_str!("shaders/screen_triangle.wgsl"),
    include_str!("shaders/filters.wgsl"),
    include_str!("shaders/dither.wgsl"),
    include_str!("shaders/film_grain.wgsl"),
    include_str!("shaders/fxaa.wgsl")
);

/// The FXAA pipeline, and how it reads the image.
pub(crate) struct FxaaPass {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
}

impl FxaaPass {
    /// The pass drawing into the surface, of `format`, with the `film_grain`.
    pub(crate) fn new(device: &Device, format: TextureFormat, film_grain: &FilmGrain) -> Self {
        let layout = sampled_layout(device, ANTI_ALIASING_PASS, &[IMAGE_BINDING]);
        let pipeline = ScreenPipeline {
            label: ANTI_ALIASING_PASS,
            shader: SHADER,
            fragment: FRAGMENT_MAIN,
            bind_groups: &[&layout, film_grain.layout()],
            formats: &[format],
            blend: None,
        }
        .create(device);
        Self { pipeline, layout }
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

    /// Records into `encoder` the pass smoothing the image `bound` reads into `target`, with the `film_grain`,
    /// timed by `timer`; returns it, for what is drawn over the image.
    pub(crate) fn record<'encoder>(
        &self,
        encoder: &'encoder mut CommandEncoder,
        timer: &mut GpuTimer,
        (target, film_grain): (&TextureView, &FilmGrain),
        bound: &BindGroup,
    ) -> RenderPass<'encoder> {
        let mut pass = begin_screen_pass(
            encoder,
            ANTI_ALIASING_PASS,
            target,
            timer.pass(ANTI_ALIASING_PASS),
        );
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bound, &[]);
        pass.set_bind_group(FILM_GRAIN_GROUP, film_grain.bind_group(), &[]);
        draw_screen_triangle(&mut pass);
        pass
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
        assert!(include_str!("shaders/fxaa.wgsl").contains(&format!(
            "const FILM_GRAIN_GROUP: u32 = {FILM_GRAIN_GROUP}u;"
        )));
    }
}
