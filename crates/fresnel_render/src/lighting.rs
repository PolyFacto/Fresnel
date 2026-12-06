//! The lighting of the opaque pixels of the sprites, deferred: the opaque pass writes what each
//! pixel is made of into the buffers of the lighting, and the lighting pass then lights every
//! pixel of the screen once, into the HDR target.
//!
//! The buffers hold, for each opaque pixel, the colour of its image, its normal and its ORM. With
//! the depth buffer, which gives the point of the world each pixel shows, they are what the
//! ambient light and the dynamic lights read (`lights.rs`). The semi-transparent pixels, which
//! the buffers cannot hold, are lit as they are drawn, by the same model (`pbr.wgsl` and
//! `lights.wgsl`).

use std::num::NonZero;

use bytemuck::{Pod, Zeroable};
use fresnel_math::IsoProjection;

use crate::AmbientLight;
use crate::hdr::{HDR_FORMAT, TRIANGLE_VERTICES};
use crate::lights::LightBuffers;
use crate::material::world_up;
use crate::pass::srgb_to_linear;

/// The source of the shader of the lighting pass, after the vertex shader that covers the
/// target, the mapping of the depths, which it reads back, the rays through the depth buffer,
/// which cast the shadows, the PBR model and the dynamic lights, which it shares with the
/// semi-transparent pixels.
pub(crate) const LIGHTING_SHADER: &str = concat!(
    include_str!("fullscreen.wgsl"),
    include_str!("depth.wgsl"),
    include_str!("ray.wgsl"),
    include_str!("pbr.wgsl"),
    include_str!("lights.wgsl"),
    include_str!("lighting.wgsl"),
);

/// The label of the lighting pass and of its pipeline.
const LABEL: &str = "lighting";

/// The format of the colours of the opaque pixels: the linear colours of their images, kept in
/// sRGB as the images are, with an alpha of `1.0` where an opaque pixel is drawn and `0.0`
/// elsewhere.
pub(crate) const ALBEDO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// The format of the normals of the opaque pixels, in the space of the camera, each component
/// from `-1` to `1` stored from `0` to `1`: 10 bits each, which every GPU draws into.
pub(crate) const NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgb10a2Unorm;
/// The format of the ORM of the opaque pixels: the ambient occlusion, the roughness and the
/// metallic.
pub(crate) const ORM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The formats of the buffers of the lighting, in the order of the targets of the opaque pass.
pub(crate) const LIGHTING_BUFFER_FORMATS: [wgpu::TextureFormat; 3] =
    [ALBEDO_FORMAT, NORMAL_FORMAT, ORM_FORMAT];

/// The ambient light of a frame, as the shaders read it from its uniform buffer: `Ambient` in
/// `pbr.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct AmbientUniform {
    /// The linear colour of the sky, times the intensity, then `0.0`.
    sky: [f32; 4],
    /// The linear colour of the ground, times the intensity, then `0.0`.
    ground: [f32; 4],
    /// The direction up of the world, in the space of the camera, then `0.0`.
    up: [f32; 4],
}

impl AmbientUniform {
    /// The uniform of `ambient`, seen through `projection`.
    pub(crate) fn new(ambient: &AmbientLight, projection: &IsoProjection) -> Self {
        let linear = |color: [u8; 3]| {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a linear channel of an sRGB byte is between 0 and 1, which `f32` holds"
            )]
            let [red, green, blue] = color.map(|channel| srgb_to_linear(channel) as f32);
            let intensity = ambient.intensity;
            [red * intensity, green * intensity, blue * intensity, 0.0]
        };
        Self {
            sky: linear(ambient.sky),
            ground: linear(ambient.ground),
            up: world_up(projection).extend(0.0).to_array(),
        }
    }
}

/// The lighting pass: lights each opaque pixel of the buffers of the lighting into the HDR
/// target, over the background.
pub(crate) struct LightingPass {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    /// The uniform buffer of the ambient light of the frame, which the semi-transparent pixels
    /// read too.
    ambient: wgpu::Buffer,
    buffers: LightingBuffers,
    /// The bind group of the ambient light, the buffers of the lighting, the depth buffer and the
    /// lights, created again with any of them.
    bind_group: wgpu::BindGroup,
    /// The background, in the linear colours of the HDR target.
    clear_color: wgpu::Color,
}

impl LightingPass {
    /// The lighting pass, which draws `clear_color`, in linear colours, where no opaque pixel
    /// is, reading the depths of `depth` and the lights of `lights`.
    pub(crate) fn new(
        device: &wgpu::Device,
        clear_color: wgpu::Color,
        depth: &wgpu::TextureView,
        lights: &LightBuffers,
    ) -> Self {
        let buffer_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                // Read one texel per pixel, without filtering.
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let [frame, light_list, tiles, indices] = LightBuffers::layout_entries();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[
                ambient_layout_entry(0),
                buffer_entry(1),
                buffer_entry(2),
                buffer_entry(3),
                depth_layout_entry(),
                frame,
                light_list,
                tiles,
                indices,
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(LABEL),
            source: wgpu::ShaderSource::Wgsl(LIGHTING_SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(LABEL),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(LABEL),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let ambient = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ambient light"),
            size: size_of::<AmbientUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let buffers = LightingBuffers::new(device, (1, 1));
        let bind_group = bind_group(device, &layout, &ambient, &buffers, depth, lights);
        Self {
            layout,
            pipeline,
            ambient,
            buffers,
            bind_group,
            clear_color,
        }
    }

    /// The uniform buffer of the ambient light, which the semi-transparent pixels read too.
    pub(crate) fn ambient(&self) -> &wgpu::Buffer {
        &self.ambient
    }

    /// Creates the buffers of the lighting again if the target is no longer `size` pixels, and
    /// returns whether it did: [`bind`](Self::bind) must then be called before the pass is
    /// recorded.
    pub(crate) fn fit(&mut self, device: &wgpu::Device, size: (u32, u32)) -> bool {
        let resized = size != self.buffers.size;
        if resized {
            self.buffers = LightingBuffers::new(device, size);
        }
        resized
    }

    /// Creates the bind group of the pass again, with the depth buffer `depth` and the buffers
    /// of `lights`, after one of them or the buffers of the lighting were created again.
    pub(crate) fn bind(
        &mut self,
        device: &wgpu::Device,
        depth: &wgpu::TextureView,
        lights: &LightBuffers,
    ) {
        self.bind_group = bind_group(
            device,
            &self.layout,
            &self.ambient,
            &self.buffers,
            depth,
            lights,
        );
    }

    /// Writes the ambient light of the frame, for the passes recorded after it.
    pub(crate) fn write(&self, queue: &wgpu::Queue, ambient: &AmbientUniform) {
        queue.write_buffer(&self.ambient, 0, bytemuck::bytes_of(ambient));
    }

    /// The buffers of the lighting, in the order of the targets of the opaque pass.
    pub(crate) fn targets(&self) -> [&wgpu::TextureView; 3] {
        let buffers = &self.buffers;
        [&buffers.albedo, &buffers.normal, &buffers.orm]
    }

    /// Records the lighting of the buffers into `target`, an HDR target, which it covers whole:
    /// the background where no opaque pixel is.
    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(LABEL),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(self.clear_color),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..TRIANGLE_VERTICES, 0..1);
    }
}

/// The entry of the uniform buffer of the ambient light at `binding`, read by the fragment
/// shaders.
pub(crate) fn ambient_layout_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: NonZero::new(size_of::<AmbientUniform>() as u64),
        },
        count: None,
    }
}

/// The binding of the depth buffer in the bind groups of the shaders that step rays through it:
/// `depth_buffer` in `ray.wgsl`.
pub(crate) const DEPTH_BINDING: u32 = 4;

/// The entry of the depth buffer at [`DEPTH_BINDING`], read by the fragment shaders.
pub(crate) fn depth_layout_entry() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: DEPTH_BINDING,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

/// The buffers of the lighting, as large as the target.
struct LightingBuffers {
    /// Their size, in pixels.
    size: (u32, u32),
    albedo: wgpu::TextureView,
    normal: wgpu::TextureView,
    orm: wgpu::TextureView,
}

impl LightingBuffers {
    /// Buffers of `size` pixels.
    fn new(device: &wgpu::Device, (width, height): (u32, u32)) -> Self {
        let [albedo, normal, orm] = LIGHTING_BUFFER_FORMATS.map(|format| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("lighting buffer"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            texture.create_view(&wgpu::TextureViewDescriptor::default())
        });
        Self {
            size: (width, height),
            albedo,
            normal,
            orm,
        }
    }
}

/// The bind group of `layout` that gives the lighting pass `ambient`, the buffers of the
/// lighting, the depth buffer `depth` and the buffers of `lights`.
fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    ambient: &wgpu::Buffer,
    buffers: &LightingBuffers,
    depth: &wgpu::TextureView,
    lights: &LightBuffers,
) -> wgpu::BindGroup {
    let texture = |binding, view| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    };
    let [frame, light_list, tiles, indices] = lights.entries();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(LABEL),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: ambient.as_entire_binding(),
            },
            texture(1, &buffers.albedo),
            texture(2, &buffers.normal),
            texture(3, &buffers.orm),
            texture(DEPTH_BINDING, depth),
            frame,
            light_list,
            tiles,
            indices,
        ],
    })
}

#[cfg(test)]
mod tests {
    use fresnel_math::Vec2;

    use super::*;

    #[test]
    fn shader_is_valid_wgsl() {
        crate::test_support::assert_valid_wgsl(LIGHTING_SHADER);
    }

    #[test]
    fn the_ambient_light_is_written_in_linear_colours_times_its_intensity() {
        let projection = IsoProjection::new(Vec2::new(128.0, 64.0), 64.0);
        let ambient = AmbientLight::new([255, 0, 128], [0, 255, 0], 2.0);
        let uniform = AmbientUniform::new(&ambient, &projection);
        assert_eq!(uniform.sky[..2], [2.0, 0.0]);
        assert!((f64::from(uniform.sky[2]) - 2.0 * srgb_to_linear(128)).abs() < 1e-6);
        assert_eq!(uniform.ground, [0.0, 2.0, 0.0, 0.0]);
        assert_eq!(uniform.up, world_up(&projection).extend(0.0).to_array());
    }

    #[test]
    fn the_shaders_share_one_way_to_step_rays_through_the_depth_buffer() {
        let ray = include_str!("ray.wgsl");
        for shader in [
            LIGHTING_SHADER,
            crate::pass::SPRITE_SHADER,
            crate::reflections::REFLECTION_SHADER,
        ] {
            assert!(shader.contains(ray));
            assert_eq!(shader.matches("fn surface_depth").count(), 1);
        }
    }

    #[test]
    fn the_shaders_share_one_pbr_model() {
        let pbr = include_str!("pbr.wgsl");
        for shader in [LIGHTING_SHADER, crate::pass::SPRITE_SHADER] {
            assert!(shader.contains(pbr));
            assert_eq!(shader.matches("fn ambient_light").count(), 1);
        }
    }
}
