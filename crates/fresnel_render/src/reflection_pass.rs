//! PROTOTYPE (issue #192): screen-space reflections. Rays through the G-buffer's depth
//! (`shaders/reflection_trace.wgsl`), reading the light buffer the previous frame left, then resolved at the
//! screen's resolution and blended with their history (`shaders/reflection_resolve.wgsl`); the lighting reads the
//! result as its environment's reflection. Not for `main`.

use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::UVec2;
use wgpu::util::{DeviceExt, TextureDataOrder};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferDescriptor, BufferUsages, CommandEncoder, Device, Extent3d, FilterMode, LoadOp,
    Operations, Queue, RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, Sampler,
    SamplerBindingType, ShaderStages, StoreOp, Texture, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureView, TextureViewDescriptor,
};

use crate::camera::CameraView;
use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_textures::{create_sampler, texture_entry};
use crate::gpu_timer::GpuTimer;
use crate::reflections::{ReflectionMode, Reflections};
use crate::render_target::RenderTarget;
use crate::screen_pass::{FRAGMENT_MAIN, ScreenPipeline, draw_screen_triangle};
use crate::view_uniform::{ViewUniform, with_view};

const TRACE_PASS: &str = "render.reflections.trace";
const RESOLVE_PASS: &str = "render.reflections.resolve";

const TRACE_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/thickness.wgsl",
    "shaders/reflection_settings.wgsl",
    "shaders/reflection_trace.wgsl"
);

const RESOLVE_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/reflection_settings.wgsl",
    "shaders/reflection_resolve.wgsl"
);

const TRACED: RenderTarget = RenderTarget {
    label: "render.reflections.traced",
    format: TextureFormat::Rgba16Float,
};
const TRACED_DISTANCE: RenderTarget = RenderTarget {
    label: "render.reflections.distance",
    format: TextureFormat::Rg16Float,
};
const RESOLVED: RenderTarget = RenderTarget {
    label: "render.reflections.resolved",
    format: TextureFormat::Rgba16Float,
};

const SETTINGS_GROUP: u32 = GBUFFER_GROUP + 1;

/// `ReflectionSettings` in `shaders/reflection_settings.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GpuReflectionSettings {
    mode: u32,
    scale: u32,
    steps: u32,
    frame: u32,
    reach_m: f32,
    depth_per_meter: f32,
    thickness_m: f32,
    pixels_per_meter: f32,
    max_roughness: f32,
    fade_roughness: f32,
    current_share: f32,
    has_history: u32,
}

const SETTINGS_SIZE: u64 = size_of::<GpuReflectionSettings>() as u64;

struct Targets {
    size: UVec2,
    scale: u32,
    traced: TextureView,
    distance: TextureView,
    resolved: Texture,
    resolved_view: TextureView,
    history: Texture,
    history_view: TextureView,
}

pub(crate) struct ReflectionPass {
    trace: RenderPipeline,
    resolve: RenderPipeline,
    trace_layout: BindGroupLayout,
    resolve_layout: BindGroupLayout,
    sampler: Sampler,
    settings: Buffer,
    targets: Targets,
    mode: ReflectionMode,
    frame: u32,
    has_history: bool,
    /// The environment map `FRESNEL_PROTO_ENVIRONMENT` names (`blender/light_reference.py` writes it): an
    /// equirectangular panorama, in candelas per square meter, once per level of roughness, stacked down the
    /// image; one black texel without it.
    environment: TextureView,
    /// Its levels: 0 without it.
    environment_levels: u32,
}

impl ReflectionPass {
    pub(crate) fn new(
        device: &Device,
        queue: &Queue,
        view: &ViewUniform,
        gbuffer: &GBuffer,
    ) -> Self {
        let (environment, environment_levels) = load_environment(device, queue);
        let trace_layout = create_layout(device, TRACE_PASS, &[2]);
        let resolve_layout = create_layout(device, RESOLVE_PASS, &[2, 3, 4]);
        let trace = ScreenPipeline {
            label: TRACE_PASS,
            shader: TRACE_SHADER,
            fragment: FRAGMENT_MAIN,
            bind_groups: &[view.layout(), gbuffer.layout(), &trace_layout],
            formats: &[TRACED.format, TRACED_DISTANCE.format],
            blend: None,
        }
        .create(device);
        let resolve = ScreenPipeline {
            label: RESOLVE_PASS,
            shader: RESOLVE_SHADER,
            fragment: FRAGMENT_MAIN,
            bind_groups: &[view.layout(), gbuffer.layout(), &resolve_layout],
            formats: &[RESOLVED.format],
            blend: None,
        }
        .create(device);
        Self {
            trace,
            resolve,
            trace_layout,
            resolve_layout,
            sampler: create_sampler(device, FilterMode::Linear),
            settings: device.create_buffer(&BufferDescriptor {
                label: Some(TRACE_PASS),
                size: SETTINGS_SIZE,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            targets: create_targets(device, gbuffer.size(), 1),
            mode: ReflectionMode::Off,
            frame: 0,
            has_history: false,
            environment,
            environment_levels,
        }
    }

    /// Prepares the frame; returns whether the image the lighting reads was made again.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        reflections: &Reflections,
        size: UVec2,
        camera: &CameraView,
    ) -> bool {
        let scale = if reflections.is_half_resolution { 2 } else { 1 };
        let is_remade = self.targets.size != size || self.targets.scale != scale;
        if is_remade {
            self.targets = create_targets(device, size, scale);
            self.has_history = false;
        }
        if reflections.mode != self.mode {
            self.has_history = false;
        }
        self.mode = reflections.mode;
        self.frame = self.frame.wrapping_add(1);
        let settings = GpuReflectionSettings {
            mode: match reflections.mode {
                ReflectionMode::Off => 0,
                ReflectionMode::MirrorBlur => 1,
                ReflectionMode::Stochastic => 2,
            },
            scale,
            steps: reflections.steps,
            frame: self.frame,
            reach_m: reflections.reach_m,
            depth_per_meter: camera.clip_depth_per_meter(),
            thickness_m: reflections.thickness_m,
            pixels_per_meter: size.y as f32 / camera.visible_size_m().y,
            max_roughness: reflections.max_roughness,
            fade_roughness: reflections.fade_roughness,
            current_share: reflections.current_share,
            has_history: u32::from(self.has_history),
        };
        queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&settings));
        is_remade
    }

    /// The reflections the lighting reads: the light, times the exposure, and in alpha how much of the
    /// environment's reflection it stands for.
    pub(crate) fn resolved(&self) -> &TextureView {
        &self.targets.resolved_view
    }

    /// The environment map and its levels of roughness, 0 without one.
    pub(crate) fn environment(&self) -> (&TextureView, u32) {
        (&self.environment, self.environment_levels)
    }

    /// Records the rays, reading `light_buffer` as the previous frame left it, then their resolve.
    pub(crate) fn record(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        (view, gbuffer): (&ViewUniform, &GBuffer),
        light_buffer: &TextureView,
    ) -> u32 {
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
        if self.mode == ReflectionMode::Off {
            // The lighting reads nothing.
            encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some(RESOLVE_PASS),
                color_attachments: &[attachment(&self.targets.resolved_view)],
                ..RenderPassDescriptor::default()
            });
            return 0;
        }
        let trace_group = self.bind_group(device, &self.trace_layout, &[(2, light_buffer)]);
        let resolve_group = self.bind_group(
            device,
            &self.resolve_layout,
            &[
                (2, &self.targets.traced),
                (3, &self.targets.distance),
                (4, &self.targets.history_view),
            ],
        );
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some(TRACE_PASS),
                color_attachments: &[
                    attachment(&self.targets.traced),
                    attachment(&self.targets.distance),
                ],
                timestamp_writes: timer.pass(TRACE_PASS),
                ..RenderPassDescriptor::default()
            });
            pass.set_pipeline(&self.trace);
            pass.set_bind_group(0, view.bind_group(), &[]);
            pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
            pass.set_bind_group(SETTINGS_GROUP, &trace_group, &[]);
            draw_screen_triangle(&mut pass);
        }
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some(RESOLVE_PASS),
                color_attachments: &[attachment(&self.targets.resolved_view)],
                timestamp_writes: timer.pass(RESOLVE_PASS),
                ..RenderPassDescriptor::default()
            });
            pass.set_pipeline(&self.resolve);
            pass.set_bind_group(0, view.bind_group(), &[]);
            pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
            pass.set_bind_group(SETTINGS_GROUP, &resolve_group, &[]);
            draw_screen_triangle(&mut pass);
        }
        encoder.copy_texture_to_texture(
            self.targets.resolved.as_image_copy(),
            self.targets.history.as_image_copy(),
            self.targets.resolved.size(),
        );
        self.has_history = true;
        2
    }

    fn bind_group(
        &self,
        device: &Device,
        layout: &BindGroupLayout,
        textures: &[(u32, &TextureView)],
    ) -> BindGroup {
        let mut entries = vec![
            BindGroupEntry {
                binding: 0,
                resource: self.settings.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Sampler(&self.sampler),
            },
        ];
        entries.extend(textures.iter().map(|&(binding, view)| BindGroupEntry {
            binding,
            resource: BindingResource::TextureView(view),
        }));
        device.create_bind_group(&BindGroupDescriptor {
            label: Some(TRACE_PASS),
            layout,
            entries: &entries,
        })
    }
}

fn create_layout(device: &Device, label: &str, textures: &[u32]) -> BindGroupLayout {
    let mut entries = vec![
        BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: NonZeroU64::new(SETTINGS_SIZE),
            },
            count: None,
        },
        BindGroupLayoutEntry {
            binding: 1,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
            count: None,
        },
    ];
    entries.extend(textures.iter().copied().map(texture_entry));
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

/// The environment map the environment names, or a black texel: a header of three `u32` (width, height of one
/// level, levels), then the levels' texels, four half floats each.
fn load_environment(device: &Device, queue: &Queue) -> (TextureView, u32) {
    const HEADER: usize = 12;
    let file =
        std::env::var_os("FRESNEL_PROTO_ENVIRONMENT").and_then(|path| std::fs::read(path).ok());
    let (width, height, levels, texels) = match &file {
        Some(bytes) if bytes.len() > HEADER => {
            let word = |index: usize| {
                u32::from_le_bytes(bytes[index * 4..index * 4 + 4].try_into().expect("4 bytes"))
            };
            (word(0), word(1) * word(2), word(2), &bytes[HEADER..])
        }
        _ => (1, 1, 0, &[0_u8; 8][..]),
    };
    let texture = device.create_texture_with_data(
        queue,
        &TextureDescriptor {
            label: Some("render.reflections.environment"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
        TextureDataOrder::LayerMajor,
        texels,
    );
    (
        texture.create_view(&TextureViewDescriptor::default()),
        levels,
    )
}

fn create_targets(device: &Device, size: UVec2, scale: u32) -> Targets {
    let traced_size = (size / scale).max(UVec2::ONE);
    let resolved = RESOLVED.create_texture(device, size, TextureUsages::COPY_SRC);
    let history = RESOLVED.create_texture(device, size, TextureUsages::COPY_DST);
    Targets {
        size,
        scale,
        traced: TRACED.create(device, traced_size),
        distance: TRACED_DISTANCE.create(device, traced_size),
        resolved_view: resolved.create_view(&TextureViewDescriptor::default()),
        resolved,
        history_view: history.create_view(&TextureViewDescriptor::default()),
        history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shaders_compile() {
        assert_shader_is_valid(TRACE_SHADER);
        assert_shader_is_valid(RESOLVE_SHADER);
    }
}
