//! The pass that draws the sprites through the camera into a target.

use std::num::NonZero;

use fresnel_assets::Assets;
use fresnel_ecs::World;
use fresnel_math::WorldPos;

use crate::batch::{SpriteBatches, SpriteInstance};
use crate::textures::Textures;
use crate::view::View;
use crate::{Camera, RenderConfig, Sprite};

/// The vertices of the quad of a sprite, in a triangle strip.
const QUAD_VERTICES: u32 = 4;
/// The number of sprites the instance buffer holds at first. It grows to the next power of two
/// when a frame draws more.
const INITIAL_INSTANCES: usize = 1024;

/// sRGB values up to this one are on the linear segment of the sRGB curve.
const SRGB_LINEAR_LIMIT: f64 = 0.040_45;
/// The slope of the linear segment of the sRGB curve.
const SRGB_LINEAR_SLOPE: f64 = 12.92;
/// The offset of the power segment of the sRGB curve.
const SRGB_OFFSET: f64 = 0.055;
/// The exponent of the power segment of the sRGB curve.
const SRGB_GAMMA: f64 = 2.4;

/// Draws the sprites of a world through its camera.
pub(crate) struct SpritePass {
    config: RenderConfig,
    pipeline: wgpu::RenderPipeline,
    view_buffer: wgpu::Buffer,
    view_bind_group: wgpu::BindGroup,
    instance_buffer: wgpu::Buffer,
    /// How many instances the instance buffer holds.
    instance_capacity: usize,
    textures: Textures,
    batches: SpriteBatches,
    /// The background, in the linear colours of the target.
    clear_color: wgpu::Color,
    /// Whether a world with several cameras was already reported, so that it is logged once.
    warned_cameras: bool,
}

impl SpritePass {
    /// The pass of the sprites of a game set up by `config`, drawing into targets of
    /// `target_format`.
    pub(crate) fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        config: RenderConfig,
    ) -> Self {
        let (width, height) = config.reference_size;
        assert!(
            width > 0 && height > 0,
            "the reference resolution must not be empty, got {width}×{height}"
        );
        let textures = Textures::new(device);
        let view_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sprite view"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZero::new(size_of::<View>() as u64),
                },
                count: None,
            }],
        });
        let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprite view"),
            size: size_of::<View>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite view"),
            layout: &view_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: view_buffer.as_entire_binding(),
            }],
        });
        let pipeline = create_pipeline(device, target_format, &view_layout, textures.layout());
        let [red, green, blue] = config.clear_color.map(srgb_to_linear);
        Self {
            config,
            pipeline,
            view_buffer,
            view_bind_group,
            instance_buffer: create_instance_buffer(device, INITIAL_INSTANCES),
            instance_capacity: INITIAL_INSTANCES,
            textures,
            batches: SpriteBatches::default(),
            clear_color: wgpu::Color {
                r: red,
                g: green,
                b: blue,
                a: 1.0,
            },
            warned_cameras: false,
        }
    }

    /// Forgets the textures of the images that the last update of `assets` reloaded, so that the
    /// next [`prepare`](Self::prepare) uploads their new version.
    ///
    /// Called every frame, drawn or not: the next update of the assets forgets the reloads.
    pub(crate) fn forget_reloaded(&mut self, assets: &Assets) {
        self.textures.forget_reloaded(assets);
    }

    /// Reads the camera and the sprites of `world`, uploads the images not uploaded yet, and
    /// writes the buffers of the frame, for a target of `target_size`
    /// pixels.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &mut World,
        assets: &Assets,
        target_size: (u32, u32),
    ) {
        fresnel_profile::zone!("prepare sprites");
        self.batches.clear();
        let Some(camera) = self.camera(world) else {
            return;
        };
        let projection = self.config.projection;
        for sprite in world.query::<&Sprite>() {
            let Some(image) = self
                .textures
                .get_or_upload(device, queue, assets, sprite.image)
            else {
                continue;
            };
            let (depth, instance) = sprite.layout(&projection, image.size);
            self.batches.push(depth, sprite.image.index(), instance);
        }
        self.batches.build();

        let view = View::new(
            target_size,
            self.config.reference_size,
            projection.to_screen(camera),
        );
        queue.write_buffer(&self.view_buffer, 0, bytemuck::bytes_of(&view));
        let instances = self.batches.instances();
        if instances.len() > self.instance_capacity {
            self.instance_capacity = instances.len().next_power_of_two();
            self.instance_buffer = create_instance_buffer(device, self.instance_capacity);
        }
        queue.write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(instances));
    }

    /// Records the drawing of the sprites prepared by [`prepare`](Self::prepare) into `target`,
    /// over the background.
    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        fresnel_profile::zone!("encode sprites");
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sprites"),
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
        if self.batches.batches().is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.view_bind_group, &[]);
        pass.set_vertex_buffer(0, self.instance_buffer.slice(..));
        for batch in self.batches.batches() {
            // Every batch was made from an uploaded texture, in `prepare`.
            if let Some(image) = self.textures.get(batch.texture) {
                pass.set_bind_group(1, &image.bind_group, &[]);
                pass.draw(0..QUAD_VERTICES, batch.instances.clone());
            }
        }
    }

    /// The position of the camera of `world`, if it has one.
    fn camera(&mut self, world: &mut World) -> Option<WorldPos> {
        let mut cameras = world.query::<&Camera>();
        let camera = cameras.next()?.position;
        if cameras.next().is_some() && !self.warned_cameras {
            fresnel_log::warn!("the world holds several cameras: the renderer draws through one");
            self.warned_cameras = true;
        }
        Some(camera)
    }
}

/// Creates the pipeline that draws the sprites into targets of `target_format`.
fn create_pipeline(
    device: &wgpu::Device,
    target_format: wgpu::TextureFormat,
    view_layout: &wgpu::BindGroupLayout,
    image_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("sprite.wgsl"));
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("sprites"),
        bind_group_layouts: &[Some(view_layout), Some(image_layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sprites"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<SpriteInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2],
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fragment"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                // The images are not premultiplied.
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Creates an instance buffer that holds `capacity` sprites.
fn create_instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sprite instances"),
        size: (capacity * size_of::<SpriteInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Converts an sRGB channel, as in an image, to the linear value the GPU blends with.
fn srgb_to_linear(channel: u8) -> f64 {
    let value = f64::from(channel) / f64::from(u8::MAX);
    if value <= SRGB_LINEAR_LIMIT {
        value / SRGB_LINEAR_SLOPE
    } else {
        ((value + SRGB_OFFSET) / (1.0 + SRGB_OFFSET)).powf(SRGB_GAMMA)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_ends_stay_the_same() {
        assert_eq!(srgb_to_linear(0), 0.0);
        assert!((srgb_to_linear(u8::MAX) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn srgb_middle_grey_is_darker_in_linear() {
        assert!((srgb_to_linear(128) - 0.2158).abs() < 1e-4);
        assert!((srgb_to_linear(10) - 0.003_035).abs() < 1e-6);
    }

    #[test]
    fn shader_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(include_str!("sprite.wgsl")).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap();
    }
}
