//! The screen-space reflections' passes (ADR 0084), before the lighting: the G-buffer's depth brought down to a
//! pyramid (`depth_pyramid.rs`), one mirror ray a pixel through it (`shaders/reflection_trace.wgsl`), reading the
//! light buffer as the previous frame left it, then the rays gathered at the screen's resolution over a disk as wide as the roughness and the distance to what was hit
//! say (`shaders/reflection_gather.wgsl`). The lighting reads the result as its environment's reflection.

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BindGroupLayout, CommandEncoder, Device, FilterMode, LoadOp, Operations, Queue,
    RenderPass, RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, Sampler,
    ShaderStages, StoreOp, TextureFormat, TextureView,
};

use crate::camera::CameraView;
use crate::depth_pyramid::{DepthPyramid, DepthPyramidStages};
use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_textures::create_sampler;
use crate::gpu_timer::GpuTimer;
use crate::post_process::PostProcess;
use crate::reflections::{ReflectionQuality, Reflections};
use crate::render_target::RenderTarget;
use crate::screen_pass::{
    FRAGMENT_MAIN, ScreenPipeline, begin_screen_pass, draw_screen_triangle,
    sampled_and_loaded_layout, sampled_bind_group, sampled_layout,
};
use crate::uniform::Uniform;
use crate::view_uniform::{ViewUniform, with_view};

/// The GPU zones of the two passes: the rays, then their gathering.
pub(crate) const TRACE_PASS: &str = "render.reflections.trace";
pub(crate) const GATHER_PASS: &str = "render.reflections.gather";
/// Draw calls of the rays and their gathering: one each.
const RAY_DRAWS: u32 = 2;

const TRACE_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/thickness.wgsl",
    "shaders/reflection_settings.wgsl",
    "shaders/reflection_trace.wgsl"
);

const GATHER_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/reflection_settings.wgsl",
    "shaders/reflection_gather.wgsl"
);

/// The rays' light, under the frame's exposure, and in alpha how far it can be trusted: 8 bytes a pixel of the rays.
const TRACED: RenderTarget = RenderTarget {
    label: "render.reflections.traced",
    format: TextureFormat::Rgba16Float,
};
/// The rays' length in meters and the roughness they were found for: 4 bytes a pixel of the rays.
const TRACED_RAY: RenderTarget = RenderTarget {
    label: "render.reflections.ray",
    format: TextureFormat::Rg16Float,
};
/// The gathered reflections, which the lighting reads: their light, under the frame's exposure, and in alpha how
/// much of the environment's reflection it stands for. 8 bytes a pixel of the screen.
const GATHERED: RenderTarget = RenderTarget {
    label: "render.reflections.gathered",
    format: TextureFormat::Rgba16Float,
};

/// Where the reflections' shaders bind their settings (`shaders/reflection_settings.wgsl`), after the view and the
/// G-buffer, then the images a pass reads.
const SETTINGS_GROUP: u32 = GBUFFER_GROUP + 1;
const IMAGES_GROUP: u32 = SETTINGS_GROUP + 1;
/// Where the rays' shader binds the light buffer, after the sampler reading it, then the depth pyramid, and where
/// the gathering's binds the rays' two images.
const PREVIOUS_LIGHT_BINDING: u32 = 1;
const DEPTH_PYRAMID_BINDING: u32 = 2;
const TRACED_BINDINGS: [u32; 2] = [1, 2];

/// `ReflectionSettings` in `shaders/reflection_settings.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct GpuReflectionSettings {
    /// Screen pixels along each side of a pixel of the rays.
    scale: u32,
    steps: u32,
    reach_m: f32,
    /// [`Shadows::thickness_m`](crate::Shadows::thickness_m).
    thickness_m: f32,
    /// Screen pixels a meter across the screen spans.
    pixels_per_meter: f32,
    /// This frame's exposure over the previous frame's; 0 while the light buffer holds no previous frame.
    light_scale: f32,
    /// [`FramePostProcess::reflection_intensity`](crate::FramePostProcess::reflection_intensity), from 0 to 1.
    intensity: f32,
    /// [`FramePostProcess::reflection_max_roughness`](crate::FramePostProcess::reflection_max_roughness), within
    /// what it may be.
    max_roughness: f32,
}

/// What the reflections of a frame are found from.
pub(crate) struct ReflectionFrame<'a> {
    /// The player's setting: `None` turns the reflections off.
    pub(crate) quality: Option<ReflectionQuality>,
    /// The game's look.
    pub(crate) look: Reflections,
    /// The place's look: [`FramePostProcess::reflection_intensity`](crate::FramePostProcess::reflection_intensity)
    /// and [`FramePostProcess::reflection_max_roughness`](crate::FramePostProcess::reflection_max_roughness).
    pub(crate) intensity: f32,
    pub(crate) max_roughness: f32,
    /// [`Shadows::thickness_m`](crate::Shadows::thickness_m): how far behind its front a surface without a
    /// thickness is taken to fill.
    pub(crate) thickness_m: f32,
    /// The G-buffer's size, pixels.
    pub(crate) screen: UVec2,
    pub(crate) camera: &'a CameraView,
    /// [`Exposure::scale`](crate::Exposure::scale): what the frame's light is multiplied by in the light buffer.
    pub(crate) exposure: f32,
    /// The light buffer and the G-buffer's depth, of the screen's size: made again only when the screen's size
    /// changes.
    pub(crate) light_buffer: &'a TextureView,
    pub(crate) depth: &'a TextureView,
}

/// What the previous frame left in the light buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PreviousLight {
    /// The light buffer's size then, pixels.
    screen: UVec2,
    /// What the light was multiplied by.
    exposure: f32,
}

impl PreviousLight {
    /// What brings the previous frame's light under a frame's `exposure`, the light buffer being `screen` pixels
    /// now: 0 if it was made again since, and holds nothing.
    fn scale_to(self, screen: UVec2, exposure: f32) -> f32 {
        if self.screen == screen && self.exposure > 0.0 {
            exposure / self.exposure
        } else {
            0.0
        }
    }
}

/// The images of a frame's reflections, and the groups reading them.
struct Targets {
    screen: UVec2,
    /// Screen pixels along each side of a pixel of the rays.
    scale: u32,
    traced: TextureView,
    traced_ray: TextureView,
    gathered: TextureView,
    /// The frame's depth brought down, which the rays walk through.
    depths: DepthPyramid,
    /// The light buffer and the depth pyramid, for the rays.
    trace_group: BindGroup,
    /// The rays' images, for their gathering.
    gather_group: BindGroup,
}

impl Targets {
    fn new(
        device: &Device,
        stages: &Stages,
        (screen, scale): (UVec2, u32),
        (light_buffer, depth): (&TextureView, &TextureView),
    ) -> Self {
        let rays = (screen / scale).max(UVec2::ONE);
        let depths = DepthPyramid::new(device, &stages.depths, screen, depth);
        let traced = TRACED.create(device, rays);
        let traced_ray = TRACED_RAY.create(device, rays);
        let trace_group = sampled_bind_group(
            device,
            TRACE_PASS,
            &stages.trace_layout,
            &stages.sampler,
            &[
                (PREVIOUS_LIGHT_BINDING, light_buffer),
                (DEPTH_PYRAMID_BINDING, depths.levels()),
            ],
        );
        let gather_group = sampled_bind_group(
            device,
            GATHER_PASS,
            &stages.gather_layout,
            &stages.sampler,
            &[
                (TRACED_BINDINGS[0], &traced),
                (TRACED_BINDINGS[1], &traced_ray),
            ],
        );
        Self {
            screen,
            scale,
            traced,
            traced_ray,
            gathered: GATHERED.create(device, screen),
            depths,
            trace_group,
            gather_group,
        }
    }
}

/// The passes' pipelines and how they bind what they read.
struct Stages {
    depths: DepthPyramidStages,
    trace: RenderPipeline,
    gather: RenderPipeline,
    trace_layout: BindGroupLayout,
    gather_layout: BindGroupLayout,
    /// Reads the light buffer between its texels.
    sampler: Sampler,
}

impl Stages {
    fn new(
        device: &Device,
        view: &ViewUniform,
        gbuffer: &GBuffer,
        settings: &BindGroupLayout,
    ) -> Self {
        let trace_layout = sampled_and_loaded_layout(
            device,
            TRACE_PASS,
            &[PREVIOUS_LIGHT_BINDING],
            &[DEPTH_PYRAMID_BINDING],
        );
        let gather_layout = sampled_layout(device, GATHER_PASS, &TRACED_BINDINGS);
        let pipeline = |label, shader, images, formats: &[TextureFormat]| {
            ScreenPipeline {
                label,
                shader,
                fragment: FRAGMENT_MAIN,
                bind_groups: &[view.layout(), gbuffer.layout(), settings, images],
                formats,
                blend: None,
            }
            .create(device)
        };
        Self {
            depths: DepthPyramidStages::new(device),
            trace: pipeline(
                TRACE_PASS,
                TRACE_SHADER,
                &trace_layout,
                &[TRACED.format, TRACED_RAY.format],
            ),
            gather: pipeline(
                GATHER_PASS,
                GATHER_SHADER,
                &gather_layout,
                &[GATHERED.format],
            ),
            trace_layout,
            gather_layout,
            sampler: create_sampler(device, FilterMode::Linear),
        }
    }
}

/// The reflections' passes, their settings and their images.
pub(crate) struct ReflectionPass {
    stages: Stages,
    settings: Uniform<GpuReflectionSettings>,
    /// `None` while the reflections are off.
    targets: Option<Targets>,
    /// What the lighting reads while the reflections are off: one texel, trusted for nothing.
    idle: TextureView,
    /// What the previous frame left in the light buffer; `None` before the first frame.
    previous_light: Option<PreviousLight>,
}

impl ReflectionPass {
    /// The passes, reading `view` and `gbuffer`; off until [`prepare`](Self::prepare) says otherwise.
    pub(crate) fn new(device: &Device, view: &ViewUniform, gbuffer: &GBuffer) -> Self {
        let settings = Uniform::new(device, "render.reflections", ShaderStages::FRAGMENT);
        Self {
            stages: Stages::new(device, view, gbuffer, settings.layout()),
            settings,
            targets: None,
            idle: GATHERED.create(device, UVec2::ONE),
            previous_light: None,
        }
    }

    /// Prepares the reflections of `frame`: makes the images when the reflections turn on or the screen's size or
    /// the rays' resolution changes, frees them when they turn off, and sets the settings. Returns whether the image
    /// the lighting reads ([`gathered`](Self::gathered)) is another one than at the previous frame.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        frame: &ReflectionFrame<'_>,
    ) -> bool {
        let light_scale = self.previous_light.map_or(0.0, |previous| {
            previous.scale_to(frame.screen, frame.exposure)
        });
        self.previous_light = Some(PreviousLight {
            screen: frame.screen,
            exposure: frame.exposure,
        });
        let Some(quality) = frame.quality else {
            return self.targets.take().is_some();
        };
        let scale = quality.resolution.scale();
        self.settings.write(
            queue,
            &GpuReflectionSettings {
                scale,
                steps: quality.steps.max(1),
                reach_m: frame.look.reach_m,
                thickness_m: frame.thickness_m,
                pixels_per_meter: frame.screen.y as f32 / frame.camera.visible_size_m().y,
                light_scale,
                intensity: frame.intensity.clamp(0.0, 1.0),
                max_roughness: frame
                    .max_roughness
                    .clamp(0.0, PostProcess::MAX_REFLECTION_ROUGHNESS),
            },
        );
        let is_kept = self
            .targets
            .as_ref()
            .is_some_and(|targets| targets.screen == frame.screen && targets.scale == scale);
        if !is_kept {
            self.targets = Some(Targets::new(
                device,
                &self.stages,
                (frame.screen, scale),
                (frame.light_buffer, frame.depth),
            ));
        }
        !is_kept
    }

    /// The reflections the lighting reads: their light, under the frame's exposure, and in alpha how much of the
    /// environment's reflection it stands for; one texel standing for nothing while the reflections are off.
    pub(crate) fn gathered(&self) -> &TextureView {
        self.targets
            .as_ref()
            .map_or(&self.idle, |targets| &targets.gathered)
    }

    /// Records into `encoder` the depth pyramid, the rays, reading `view`, `gbuffer`, the pyramid and the light
    /// buffer as the previous frame left it, then their gathering, timed by `timer`; returns their draw calls: none
    /// while the reflections are off.
    pub(crate) fn record(
        &self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        (view, gbuffer): (&ViewUniform, &GBuffer),
    ) -> u32 {
        let Some(targets) = &self.targets else {
            return 0;
        };
        let attachment = |view| {
            Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })
        };
        let depth_draws = targets.depths.record(encoder, timer, &self.stages.depths);
        let reads = (view, gbuffer, &self.settings);
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some(TRACE_PASS),
                color_attachments: &[attachment(&targets.traced), attachment(&targets.traced_ray)],
                timestamp_writes: timer.pass(TRACE_PASS),
                ..RenderPassDescriptor::default()
            });
            draw_stage(&mut pass, &self.stages.trace, reads, &targets.trace_group);
        }
        let mut pass = begin_screen_pass(
            encoder,
            GATHER_PASS,
            &targets.gathered,
            timer.pass(GATHER_PASS),
        );
        draw_stage(&mut pass, &self.stages.gather, reads, &targets.gather_group);
        depth_draws + RAY_DRAWS
    }
}

/// Draws one of the reflections' passes into `pass` through `pipeline`, reading the view, the G-buffer, the settings
/// and its `images`: one draw call.
fn draw_stage(
    pass: &mut RenderPass<'_>,
    pipeline: &RenderPipeline,
    (view, gbuffer, settings): (&ViewUniform, &GBuffer, &Uniform<GpuReflectionSettings>),
    images: &BindGroup,
) {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, view.bind_group(), &[]);
    pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
    pass.set_bind_group(SETTINGS_GROUP, settings.bind_group(), &[]);
    pass.set_bind_group(IMAGES_GROUP, images, &[]);
    draw_screen_triangle(pass);
}

#[cfg(test)]
mod tests {
    use std::mem::size_of;

    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shaders_compile() {
        assert_shader_is_valid(TRACE_SHADER);
        assert_shader_is_valid(GATHER_SHADER);
    }

    #[test]
    fn settings_layout_matches_the_shader() {
        // Two `u32` and six `f32`, packed.
        assert_eq!(size_of::<GpuReflectionSettings>(), 32);
    }

    #[test]
    fn the_images_are_bound_where_the_shaders_read_them() {
        let settings = include_str!("shaders/reflection_settings.wgsl");
        assert!(settings.contains(&format!(
            "@group({SETTINGS_GROUP}) @binding(0)\nvar<uniform> reflection: ReflectionSettings;"
        )));
        let trace = include_str!("shaders/reflection_trace.wgsl");
        assert!(trace.contains(&format!(
            "@group({IMAGES_GROUP}) @binding({PREVIOUS_LIGHT_BINDING})\nvar previous_light: texture_2d<f32>;"
        )));
        assert!(trace.contains(&format!(
            "@group({IMAGES_GROUP}) @binding({DEPTH_PYRAMID_BINDING})\nvar depth_pyramid: texture_2d<f32>;"
        )));
        let gather = include_str!("shaders/reflection_gather.wgsl");
        for (binding, name) in TRACED_BINDINGS.into_iter().zip(["traced", "traced_ray"]) {
            assert!(gather.contains(&format!(
                "@group({IMAGES_GROUP}) @binding({binding})\nvar {name}: texture_2d<f32>;"
            )));
        }
    }

    #[test]
    fn the_previous_light_is_brought_under_the_frame_s_exposure() {
        let previous = PreviousLight {
            screen: UVec2::new(1280, 720),
            exposure: 0.5,
        };
        assert_eq!(previous.scale_to(UVec2::new(1280, 720), 1.0), 2.0);
    }

    #[test]
    fn a_light_buffer_made_again_holds_no_previous_light() {
        let previous = PreviousLight {
            screen: UVec2::new(1280, 720),
            exposure: 0.5,
        };
        assert_eq!(previous.scale_to(UVec2::new(1920, 1080), 0.5), 0.0);
    }

    #[test]
    fn the_images_hold_twelve_bytes_a_ray_and_eight_a_pixel() {
        let bytes = |target: RenderTarget| target.format.block_copy_size(None);
        assert_eq!(bytes(TRACED), Some(8));
        assert_eq!(bytes(TRACED_RAY), Some(4));
        assert_eq!(bytes(GATHERED), Some(8));
    }
}
