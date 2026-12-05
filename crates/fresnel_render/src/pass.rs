//! The passes that draw the sprites through the camera into a target: the opaque pass, with a
//! depth buffer, then the transparency pass.

use std::collections::HashSet;
use std::num::NonZero;

use fresnel_assets::Assets;
use fresnel_ecs::{Entity, World};
use fresnel_math::WorldPos;
use fresnel_spatial::SpatialIndex;

use crate::batch::{Batch, SpriteBatches, SpriteInstance};
use crate::textures::Textures;
use crate::view::View;
use crate::visible::{ScreenRect, reach};
use crate::{Camera, RenderConfig, Sprite};

/// The vertices of the quad of a sprite, in a triangle strip.
const QUAD_VERTICES: u32 = 4;
/// The number of sprites the instance buffer holds at first. It grows to the next power of two
/// when a frame draws more.
const INITIAL_INSTANCES: usize = 1024;

/// The format of the depth buffer.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The depth of the pixels no sprite covers: the back of the depth buffer, behind every sprite.
const DEPTH_BACK: f32 = 0.0;

/// sRGB values up to this one are on the linear segment of the sRGB curve.
const SRGB_LINEAR_LIMIT: f64 = 0.040_45;
/// The slope of the linear segment of the sRGB curve.
const SRGB_LINEAR_SLOPE: f64 = 12.92;
/// The offset of the power segment of the sRGB curve.
const SRGB_OFFSET: f64 = 0.055;
/// The exponent of the power segment of the sRGB curve.
const SRGB_GAMMA: f64 = 2.4;

/// Draws the sprites of a world through its camera.
///
/// The opaque pass draws the opaque pixels of the sprites, which the depth buffer puts in front
/// of each other, whatever the order they are drawn in. The transparency pass then draws the
/// semi-transparent pixels, sorted back to front and blended over what is behind them, and
/// hidden by the opaque pixels in front of them.
pub(crate) struct SpritePass {
    config: RenderConfig,
    opaque_pipeline: wgpu::RenderPipeline,
    transparent_pipeline: wgpu::RenderPipeline,
    depth: DepthBuffer,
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
    /// The images whose sprites drew a region out of them, by the index of their handle, so that
    /// each one is logged once.
    warned_regions: HashSet<u32>,
    /// The images whose sprites reached further than the reach of the configuration, by the
    /// index of their handle, so that each one is logged once.
    warned_reaches: HashSet<u32>,
}

/// What the sprites of one frame are prepared with.
struct Frame<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    assets: &'a Assets,
    /// The world position of the camera.
    camera: WorldPos,
    /// The rectangle of the screen the target shows.
    shown: ScreenRect,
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
        let shader = device.create_shader_module(wgpu::include_wgsl!("sprite.wgsl"));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprites"),
            bind_group_layouts: &[Some(&view_layout), Some(textures.layout())],
            immediate_size: 0,
        });
        let pipeline =
            |settings| create_pipeline(device, &shader, &layout, target_format, &settings);
        let [red, green, blue] = config.clear_color.map(srgb_to_linear);
        Self {
            config,
            opaque_pipeline: pipeline(OPAQUE),
            transparent_pipeline: pipeline(TRANSPARENT),
            depth: DepthBuffer::new(device, (1, 1)),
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
            warned_regions: HashSet::new(),
            warned_reaches: HashSet::new(),
        }
    }

    /// Forgets the textures of the images that the last update of `assets` reloaded, so that the
    /// next [`prepare`](Self::prepare) uploads their new version.
    ///
    /// Called every frame, drawn or not: the next update of the assets forgets the reloads.
    pub(crate) fn forget_reloaded(&mut self, assets: &Assets) {
        self.textures.forget_reloaded(assets);
    }

    /// Reads the camera and the sprites in view of `world`, uploads the images not uploaded yet,
    /// and writes the buffers of the frame, for a target of `target_size` pixels.
    ///
    /// When `world` holds a [`SpatialIndex`], the sprites are those of the entities it finds near
    /// the screen; otherwise, every sprite of `world` is looked at. Either way, only the sprites
    /// whose image covers part of the screen are drawn.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &mut World,
        assets: &Assets,
        target_size: (u32, u32),
    ) {
        fresnel_profile::zone!("prepare sprites");
        self.depth.fit(device, target_size);
        self.batches.clear();
        let Some(camera) = self.camera(world) else {
            return;
        };
        let projection = self.config.projection;
        let view = View::new(
            target_size,
            self.config.reference_size,
            projection.to_screen(camera),
        );
        let frame = Frame {
            device,
            queue,
            assets,
            camera,
            shown: ScreenRect::shown(&view, target_size),
        };
        if let Some(index) = world.resource::<SpatialIndex>() {
            let area = frame
                .shown
                .grown(self.config.sprite_reach)
                .ground_under(&projection);
            for entity in index.within(area) {
                // An entity despawned since the index was rebuilt has no sprite any more.
                if let Some(sprite) = world.get::<Sprite>(entity) {
                    self.add(&frame, entity, sprite);
                }
            }
        } else {
            for (entity, sprite) in world.query::<(Entity, &Sprite)>() {
                self.add(&frame, entity, sprite);
            }
        }
        self.batches.build();

        queue.write_buffer(&self.view_buffer, 0, bytemuck::bytes_of(&view));
        let instances = self.batches.instances();
        if instances.len() > self.instance_capacity {
            self.instance_capacity = instances.len().next_power_of_two();
            self.instance_buffer = create_instance_buffer(device, self.instance_capacity);
        }
        queue.write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(instances));
    }

    /// Adds `sprite`, of `entity`, to the frame if its image is loaded and covers part of the
    /// screen.
    fn add(&mut self, frame: &Frame<'_>, entity: Entity, sprite: &Sprite) {
        let Some(image) =
            self.textures
                .get_or_upload(frame.device, frame.queue, frame.assets, sprite.image)
        else {
            return;
        };
        let projection = &self.config.projection;
        let Some((depth, instance)) = sprite.layout(projection, frame.camera, image.size) else {
            self.report_region(frame.assets, sprite);
            return;
        };
        if !frame.shown.overlaps(&instance) {
            return;
        }
        let sprite_reach = reach(projection, sprite.placement.position(), &instance);
        if sprite_reach > self.config.sprite_reach {
            self.report_reach(frame.assets, sprite, sprite_reach);
        }
        self.batches.push(
            depth,
            sprite.orientation,
            sprite.image.index(),
            entity,
            instance,
        );
    }

    /// The instances of the sprites the last [`prepare`](Self::prepare) kept, in the order of
    /// the transparency pass, then in the order of the opaque pass.
    #[cfg(test)]
    pub(crate) fn instances(&self) -> &[SpriteInstance] {
        self.batches.instances()
    }

    /// Records the drawing of the sprites prepared by [`prepare`](Self::prepare) into `target`,
    /// over the background: the opaque pass, then the transparency pass.
    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        fresnel_profile::zone!("encode sprites");
        // The opaque pass clears the target and the depth buffer, even without a sprite.
        let mut pass = begin_pass(
            encoder,
            OPAQUE.label,
            target,
            wgpu::Operations {
                load: wgpu::LoadOp::Clear(self.clear_color),
                store: wgpu::StoreOp::Store,
            },
            &self.depth.view,
            wgpu::Operations {
                load: wgpu::LoadOp::Clear(DEPTH_BACK),
                store: wgpu::StoreOp::Store,
            },
        );
        self.draw(&mut pass, &self.opaque_pipeline, self.batches.opaque());
        drop(pass);

        if self.batches.transparent().is_empty() {
            return;
        }
        let mut pass = begin_pass(
            encoder,
            TRANSPARENT.label,
            target,
            wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
            &self.depth.view,
            // Read only: the depth buffer is not needed once the frame is drawn.
            wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Discard,
            },
        );
        self.draw(
            &mut pass,
            &self.transparent_pipeline,
            self.batches.transparent(),
        );
    }

    /// Records the draw calls of `batches` into `pass`, with `pipeline`.
    fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        batches: &[Batch],
    ) {
        if batches.is_empty() {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.view_bind_group, &[]);
        pass.set_vertex_buffer(0, self.instance_buffer.slice(..));
        for batch in batches {
            // Every batch was made from an uploaded texture, in `prepare`.
            if let Some(image) = self.textures.get(batch.texture) {
                pass.set_bind_group(1, &image.bind_group, &[]);
                pass.draw(0..QUAD_VERTICES, batch.instances.clone());
            }
        }
    }

    /// Logs that `sprite` draws a region that does not fit in its image, once per image.
    fn report_region(&mut self, assets: &Assets, sprite: &Sprite) {
        if self.warned_regions.insert(sprite.image.index()) {
            fresnel_log::error!(
                "a sprite of {} draws the region {:?}, which is empty or out of the image: it is \
                 not drawn",
                assets.path(sprite.image).display(),
                sprite.region,
            );
        }
    }

    /// Logs that a sprite of `sprite.image` reaches `sprite_reach` reference pixels from the
    /// ground under its position, further than the reach of the configuration, once per image.
    fn report_reach(&mut self, assets: &Assets, sprite: &Sprite, sprite_reach: f32) {
        if self.warned_reaches.insert(sprite.image.index()) {
            fresnel_log::warn!(
                "a sprite of {} reaches {sprite_reach} reference pixels from the ground under its                  position, further than the sprite reach of {}: it may vanish near the edges of                  the screen",
                assets.path(sprite.image).display(),
                self.config.sprite_reach,
            );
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

/// What differs between the pipelines of the opaque pass and of the transparency pass.
struct PassSettings {
    /// The label of the pass and of its pipeline.
    label: &'static str,
    /// The entry point of the fragment shader, which keeps the pixels the pass draws.
    fragment: &'static str,
    /// How the pixels drawn are blended over the target.
    blend: Option<wgpu::BlendState>,
    /// Whether the pixels drawn write their depth.
    depth_write: bool,
}

/// The opaque pass: its pixels replace those behind them, and write their depth.
const OPAQUE: PassSettings = PassSettings {
    label: "opaque sprites",
    fragment: "opaque",
    blend: None,
    depth_write: true,
};

/// The transparency pass: its pixels are blended over those behind them, and leave the depth
/// buffer to the opaque pixels.
const TRANSPARENT: PassSettings = PassSettings {
    label: "transparent sprites",
    fragment: "transparent",
    // The images are not premultiplied.
    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
    depth_write: false,
};

/// Creates the pipeline of a pass of the sprites, drawing into targets of `target_format`.
fn create_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    target_format: wgpu::TextureFormat,
    settings: &PassSettings,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(settings.label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<SpriteInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x2,
                    1 => Float32x2,
                    2 => Float32x2,
                    3 => Float32x4
                ],
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..wgpu::PrimitiveState::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(settings.depth_write),
            // The depth grows towards the camera. Of two pixels of equal depth, the one drawn last
            // is in front: the ties between sprites are broken before (see `SpriteBatches`).
            depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(settings.fragment),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: settings.blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Begins a pass of the sprites into `target` and the depth buffer `depth`.
fn begin_pass<'encoder>(
    encoder: &'encoder mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
    target_ops: wgpu::Operations<wgpu::Color>,
    depth: &wgpu::TextureView,
    depth_ops: wgpu::Operations<f32>,
) -> wgpu::RenderPass<'encoder> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: target_ops,
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(depth_ops),
            stencil_ops: None,
        }),
        ..wgpu::RenderPassDescriptor::default()
    })
}

/// The depth buffer of the sprites, as large as the target.
struct DepthBuffer {
    /// Its size, in pixels.
    size: (u32, u32),
    view: wgpu::TextureView,
}

impl DepthBuffer {
    /// A depth buffer of `size` pixels.
    fn new(device: &wgpu::Device, (width, height): (u32, u32)) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sprite depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Self {
            size: (width, height),
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
        }
    }

    /// Creates the depth buffer again if the target is no longer `size` pixels.
    fn fit(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if size != self.size {
            *self = Self::new(device, size);
        }
    }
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
