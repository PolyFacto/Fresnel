//! The temporal anti-aliasing (`AntiAliasing::Taa`), before the bloom and tonemapping: the camera moves within a
//! pixel at each frame, through a sequence of [`JITTER_SAMPLES`] positions; the lighting draws the frame's light
//! into an image of the pass, and the pass blends it with what each pixel showed before, found through the motion
//! the sprites write into the G-buffer, into the light buffer the bloom and the output read, and into the history
//! the next frame reads (`shaders/taa.wgsl`). Off, nothing here runs and no image is made.

use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::{Mat4, UVec2, Vec2};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferDescriptor, BufferUsages, CommandEncoder, Device, FilterMode, LoadOp, Operations, Queue,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, Sampler, SamplerBindingType,
    ShaderStages, StoreOp, TextureFormat, TextureSampleType, TextureView, TextureViewDimension,
};

use crate::camera::CameraView;
use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_textures::create_sampler;
use crate::gpu_timer::GpuTimer;
use crate::lighting_pass::LIGHT_BUFFER;
use crate::render_target::RenderTarget;
use crate::screen_pass::{FRAGMENT_MAIN, SAMPLER_BINDING, ScreenPipeline, draw_screen_triangle};
use crate::view_uniform::TemporalView;

/// The pass blending the frame's light with its history. Also its name in the GPU timings.
pub(crate) const TAA_PASS: &str = "render.taa";

/// The shader: a triangle covering the screen, reading the frame's light, the history and the G-buffer.
const SHADER: &str = concat!(
    include_str!("shaders/octahedral.wgsl"),
    include_str!("shaders/screen_triangle.wgsl"),
    include_str!("shaders/gbuffer.wgsl"),
    include_str!("shaders/filters.wgsl"),
    include_str!("shaders/taa.wgsl")
);

/// The frame's light before it is blended, as the light buffer holds it: what the lighting draws into while the
/// temporal anti-aliasing runs.
const LIT_IMAGE: RenderTarget = RenderTarget {
    label: "render.taa.lit",
    format: LIGHT_BUFFER.format,
};

/// What each pixel showed, the blended light: in half floats, which keep the small part of the frame's light each
/// frame adds, where the light buffer's 11- and 10-bit floats would lose it and drift.
const HISTORY: RenderTarget = RenderTarget {
    label: "render.taa.history",
    format: TextureFormat::Rgba16Float,
};

/// Positions of the camera within a pixel before they repeat: enough to cover a pixel evenly, and all within the
/// twenty frames or so a pixel's history holds. Sixteen were measured less steady (issue #228).
const JITTER_SAMPLES: u32 = 8;

/// Where the frame's light, the history and the settings are bound (`shaders/taa.wgsl`), in group 0, after the
/// sampler.
const LIT_BINDING: u32 = 1;
const HISTORY_BINDING: u32 = 2;
const SETTINGS_BINDING: u32 = 3;

/// The settings of the shader (`Settings` in `shaders/taa.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct TaaSettings {
    /// How far the jitter moved the frame, in pixels, right and down ([`jitter`]).
    jitter_px: Vec2,
    /// 1 when the history holds the previous frame, 0 when it holds nothing yet.
    has_history: u32,
    /// Rounds the size up to a multiple of the `vec2`'s 8 bytes, as the shader's struct is.
    padding: u32,
}

/// Bytes of the settings in their buffer.
const SETTINGS_SIZE: u64 = size_of::<TaaSettings>() as u64;

/// The pipeline, its settings, the camera of the previous frame, and the images of the temporal anti-aliasing
/// while it runs.
pub(crate) struct TaaPass {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    /// Blends the four nearest texels of the history, stretches its edges.
    sampler: Sampler,
    settings: Buffer,
    /// The camera of the previous frame, without its jitter; `None` before the first.
    previous_view_projection: Option<Mat4>,
    /// The frame's position in the sequence of the jitter.
    sample: u32,
    /// `None` while the temporal anti-aliasing is off.
    targets: Option<Targets>,
}

/// The images of the temporal anti-aliasing at one size.
struct Targets {
    size: UVec2,
    /// What the lighting draws into.
    lit: TextureView,
    /// Two histories: the frame reads one and writes the other, then the next frame the other way round.
    histories: [TextureView; 2],
    /// `bind_groups[i]` reads the frame's light and `histories[i]`.
    bind_groups: [BindGroup; 2],
    /// The history the next frame reads.
    read: usize,
    /// Whether that history holds a frame: not before the first frame at this size.
    has_history: bool,
}

impl TaaPass {
    /// The pass, drawing into the light buffer; off until [`prepare`](Self::prepare) says otherwise.
    pub(crate) fn new(device: &Device, gbuffer: &GBuffer) -> Self {
        let layout = create_layout(device);
        let pipeline = ScreenPipeline {
            label: TAA_PASS,
            shader: SHADER,
            fragment: FRAGMENT_MAIN,
            bind_groups: &[&layout, gbuffer.layout()],
            formats: &[LIGHT_BUFFER.format, HISTORY.format],
            blend: None,
        }
        .create(device);
        Self {
            pipeline,
            layout,
            sampler: create_sampler(device, FilterMode::Linear),
            settings: device.create_buffer(&BufferDescriptor {
                label: Some(TAA_PASS),
                size: SETTINGS_SIZE,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            previous_view_projection: None,
            sample: 0,
            targets: None,
        }
    }

    /// Prepares the frame seen through `camera`, `size` pixels, the temporal anti-aliasing on if `is_on`; returns
    /// where the frame stands in time, for the view. Makes the images when it turns on or the size changes, the
    /// history empty; frees them when it turns off.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        is_on: bool,
        size: UVec2,
        camera: &CameraView,
    ) -> TemporalView {
        let current = camera.view_projection();
        let previous_view_projection = self.previous_view_projection.replace(current);
        let mut temporal = TemporalView {
            jitter: Vec2::ZERO,
            previous_view_projection: previous_view_projection.unwrap_or(current),
        };
        if !is_on {
            self.targets = None;
            return temporal;
        }
        if self
            .targets
            .as_ref()
            .is_none_or(|targets| targets.size != size)
        {
            self.targets = Some(self.create_targets(device, size));
        }
        let targets = self.targets.as_ref().expect("made above");
        self.sample = (self.sample + 1) % JITTER_SAMPLES;
        let jitter_px = jitter(self.sample);
        let settings = TaaSettings {
            jitter_px,
            has_history: u32::from(targets.has_history),
            padding: 0,
        };
        queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&settings));
        temporal.jitter = clip_jitter(jitter_px, size);
        temporal
    }

    /// The image the lighting draws the frame's light into, for the pass to blend it; `None` while the temporal
    /// anti-aliasing is off: the lighting draws into the light buffer.
    pub(crate) fn lit_image(&self) -> Option<&TextureView> {
        self.targets.as_ref().map(|targets| &targets.lit)
    }

    /// Records into `encoder` the pass blending the frame's light with the history, reading `gbuffer`'s motion
    /// and depth, into `light_buffer` and the other history, timed by `timer`; returns its draw calls: none while
    /// the temporal anti-aliasing is off.
    pub(crate) fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        light_buffer: &TextureView,
        gbuffer: &GBuffer,
    ) -> u32 {
        let Some(targets) = self.targets.as_mut() else {
            return 0;
        };
        let written = 1 - targets.read;
        let attachment = |view| {
            Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(wgpu::Color::BLACK),
                    store: StoreOp::Store,
                },
            })
        };
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some(TAA_PASS),
                color_attachments: &[
                    attachment(light_buffer),
                    attachment(&targets.histories[written]),
                ],
                timestamp_writes: timer.pass(TAA_PASS),
                ..RenderPassDescriptor::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &targets.bind_groups[targets.read], &[]);
            pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
            draw_screen_triangle(&mut pass);
        }
        targets.read = written;
        targets.has_history = true;
        1
    }

    /// The images at `size` pixels, the history empty.
    fn create_targets(&self, device: &Device, size: UVec2) -> Targets {
        let lit = LIT_IMAGE.create(device, size);
        let histories = [HISTORY.create(device, size), HISTORY.create(device, size)];
        let bind_groups = [0, 1].map(|read| self.bind_group(device, &lit, &histories[read]));
        Targets {
            size,
            lit,
            histories,
            bind_groups,
            read: 0,
            has_history: false,
        }
    }

    /// The bind group reading `lit` and `history`.
    fn bind_group(&self, device: &Device, lit: &TextureView, history: &TextureView) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some(TAA_PASS),
            layout: &self.layout,
            entries: &[
                BindGroupEntry {
                    binding: SAMPLER_BINDING,
                    resource: BindingResource::Sampler(&self.sampler),
                },
                BindGroupEntry {
                    binding: LIT_BINDING,
                    resource: BindingResource::TextureView(lit),
                },
                BindGroupEntry {
                    binding: HISTORY_BINDING,
                    resource: BindingResource::TextureView(history),
                },
                BindGroupEntry {
                    binding: SETTINGS_BINDING,
                    resource: self.settings.as_entire_binding(),
                },
            ],
        })
    }
}

/// How the shader declares the sampler, the frame's light, the history and the settings.
fn create_layout(device: &Device) -> BindGroupLayout {
    let texture = |binding| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(TAA_PASS),
        entries: &[
            BindGroupLayoutEntry {
                binding: SAMPLER_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
            texture(LIT_BINDING),
            texture(HISTORY_BINDING),
            BindGroupLayoutEntry {
                binding: SETTINGS_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(SETTINGS_SIZE),
                },
                count: None,
            },
        ],
    })
}

/// Where the camera stands within a pixel at position `sample` of the sequence, in pixels from the pixel's center,
/// right and down: the Halton sequence in bases 2 and 3, which covers a pixel evenly at every length.
fn jitter(sample: u32) -> Vec2 {
    // The sequence's first point is its corner: start from the second.
    Vec2::new(halton(sample + 1, 2), halton(sample + 1, 3)) - 0.5
}

/// The point `index` of the van der Corput sequence in `base`: `index`'s digits in `base` mirrored after the
/// point, from 0 to 1.
fn halton(mut index: u32, base: u32) -> f32 {
    let mut fraction = 1.0;
    let mut point = 0.0;
    while index > 0 {
        fraction /= base as f32;
        point += fraction * (index % base) as f32;
        index /= base;
    }
    point
}

/// `pixels` right and down on a screen of `size` pixels, in clip space: 2 across the screen, y going up.
fn clip_jitter(pixels: Vec2, size: UVec2) -> Vec2 {
    Vec2::new(2.0, -2.0) * pixels / size.max(UVec2::ONE).as_vec2()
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
    fn settings_layout_matches_the_shader() {
        // A `vec2<f32>` and a `u32`, padded to the `vec2`'s 8 bytes.
        assert_eq!(SETTINGS_SIZE, 16);
    }

    #[test]
    fn the_halton_sequence_mirrors_the_digits() {
        assert_eq!(halton(1, 2), 0.5);
        assert_eq!(halton(2, 2), 0.25);
        assert_eq!(halton(3, 2), 0.75);
        assert!((halton(1, 3) - 1.0 / 3.0).abs() < 1e-6);
        assert!((halton(5, 3) - 7.0 / 9.0).abs() < 1e-6);
    }

    #[test]
    fn the_jitter_stays_within_the_pixel_and_covers_it_evenly() {
        let samples: Vec<Vec2> = (0..JITTER_SAMPLES).map(jitter).collect();
        for sample in &samples {
            assert!(
                sample.abs().max_element() < 0.5,
                "{sample} leaves the pixel"
            );
        }
        let mean = samples.iter().sum::<Vec2>() / JITTER_SAMPLES as f32;
        assert!(mean.abs().max_element() < 0.1, "centered: {mean}");
        for (index, sample) in samples.iter().enumerate() {
            assert!(!samples[..index].contains(sample), "every position differs");
        }
    }

    #[test]
    fn a_pixel_of_jitter_moves_clip_space_by_a_pixel() {
        let size = UVec2::new(1920, 1080);
        let moved = clip_jitter(Vec2::new(1.0, 1.0), size);
        assert!((moved.x - 2.0 / 1920.0).abs() < 1e-9);
        assert!((moved.y + 2.0 / 1080.0).abs() < 1e-9, "down the screen");
    }
}
