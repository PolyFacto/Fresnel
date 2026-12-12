//! Draws an interface's triangles ([`UiFrame`]) into the window, over a cleared background, each draw call within its
//! rectangle, with the images the interface gave or the scene's image (ADR 0065).

mod images;
mod scene_image;

use std::mem::size_of;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::{UVec2, Vec2};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, BlendState, Buffer, BufferAddress, BufferBindingType,
    BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites, CommandEncoder, Device,
    FilterMode, FragmentState, IndexFormat, LoadOp, MultisampleState, Operations,
    PipelineCompilationOptions, PrimitiveState, Queue, RenderPassColorAttachment,
    RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor, ShaderStages, StoreOp,
    TextureFormat, TextureView, VertexBufferLayout, VertexState, VertexStepMode, vertex_attr_array,
};

use crate::frame_buffer::{BufferContents, FrameBuffer};
use crate::gpu_textures::{GpuTextures, TextureBinding, create_sampler};
use crate::gpu_timer::GpuTimer;
use crate::pipeline::shader_and_layout;
use crate::ui::{UiFilter, UiFrame, UiTexture, UiVertex};
use images::UiImages;
use scene_image::SceneImage;

/// The pass's name, in the GPU timings too.
const LABEL: &str = "render.ui";
/// The UI shader, after the sRGB transfer functions it needs.
const SHADER: &str = concat!(
    include_str!("shaders/dither.wgsl"),
    include_str!("shaders/ui.wgsl")
);
/// The vertex buffer: an editor's panels take a few thousand corners.
const VERTICES: BufferContents = BufferContents {
    label: "render.ui.vertices",
    items: "interface vertices",
    initial_capacity: 16384,
    group_len: 1,
    usage: BufferUsages::VERTEX,
};
/// The index buffer: three per triangle.
const INDICES: BufferContents = BufferContents {
    label: "render.ui.indices",
    items: "interface indices",
    initial_capacity: 32768,
    group_len: 3,
    usage: BufferUsages::INDEX,
};
/// Bytes of a vertex in the vertex buffer.
const VERTEX_SIZE: BufferAddress = size_of::<UiVertex>() as BufferAddress;
/// Where the shader reads the window's size, in group 0.
const SCREEN_BINDING: u32 = 0;
/// The group of the texture triangles read.
const TEXTURE_GROUP: u32 = 1;

/// The window's size as the UI shader reads it (`Screen` in `shaders/ui.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GpuScreen {
    size_points: Vec2,
    /// Uniform buffers hold at least 16 bytes.
    padding: Vec2,
}

/// The interface's pipelines, buffers and images, and the scene's image it shows.
pub(crate) struct UiPass {
    /// Draws with textures whose colors are premultiplied: the interface's images, the scene's.
    pipeline: RenderPipeline,
    /// Draws with textures whose colors are not: the world's.
    straight_pipeline: RenderPipeline,
    screen: Buffer,
    screen_group: BindGroup,
    images: UiImages,
    /// The window's format, which the scene's image takes.
    format: TextureFormat,
    /// How the shader declares its texture, for the scene's image.
    texture_layout: BindGroupLayout,
    scene: Option<SceneImage>,
    vertices: FrameBuffer<UiVertex>,
    indices: FrameBuffer<u32>,
}

impl UiPass {
    /// The pass drawing into images of `format`, declaring its texture as `textures` do.
    pub(crate) fn new(device: &Device, format: TextureFormat, textures: &GpuTextures) -> Self {
        let screen_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[BindGroupLayoutEntry {
                binding: SCREEN_BINDING,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let screen = device.create_buffer(&BufferDescriptor {
            label: Some(LABEL),
            size: size_of::<GpuScreen>() as BufferAddress,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some(LABEL),
            layout: &screen_layout,
            entries: &[BindGroupEntry {
                binding: SCREEN_BINDING,
                resource: screen.as_entire_binding(),
            }],
        });
        let texture_layout = textures.layout().clone();
        let layouts = (&screen_layout, &texture_layout);
        Self {
            pipeline: create_pipeline(device, format, layouts, Alpha::Premultiplied),
            straight_pipeline: create_pipeline(device, format, layouts, Alpha::Straight),
            screen,
            screen_group,
            images: UiImages::new(
                texture_layout.clone(),
                create_sampler(device, FilterMode::Linear),
                create_sampler(device, FilterMode::Nearest),
            ),
            format,
            texture_layout,
            scene: None,
            vertices: FrameBuffer::new(device, VERTICES),
            indices: FrameBuffer::new(device, INDICES),
        }
    }

    /// The image the scene is drawn into, of `size` pixels: made again when the size changes.
    pub(crate) fn scene_target(&mut self, device: &Device, size: UVec2) -> &TextureView {
        let scene = match self.scene.take() {
            Some(scene) if scene.size() == size => scene,
            _ => SceneImage::new(
                device,
                self.format,
                size,
                (
                    &self.texture_layout,
                    // Shown at its size, pixel for pixel.
                    self.images.sampler(UiFilter::Nearest),
                ),
            ),
        };
        self.scene.insert(scene).view()
    }

    /// Applies the images `frame` sets: before it draws, even when the frame has nothing to draw into, so that
    /// no change is lost.
    pub(crate) fn update_images(&mut self, device: &Device, queue: &Queue, frame: &UiFrame) {
        self.images
            .apply_sets(device, queue, frame.texture_changes());
    }

    /// Forgets the images `frame` frees: once it drew, or was skipped.
    pub(crate) fn free_images(&mut self, frame: &UiFrame) {
        self.images.apply_frees(frame.texture_changes());
    }

    /// Copies the triangles of `frame`, drawn into a window of `size` pixels, to the GPU.
    pub(crate) fn prepare(&mut self, device: &Device, queue: &Queue, frame: &UiFrame, size: UVec2) {
        let screen = GpuScreen {
            size_points: size.max(UVec2::ONE).as_vec2() / frame.pixels_per_point(),
            padding: Vec2::ZERO,
        };
        queue.write_buffer(&self.screen, 0, bytemuck::bytes_of(&screen));
        self.vertices.write(device, queue, frame.vertices());
        self.indices.write(device, queue, frame.indices());
    }

    /// Records the pass drawing the triangles of `frame`, [`prepare`](Self::prepare)d, into `target`, of `size`
    /// pixels, cleared first, timed by `timer`, the world's textures read from `textures`; returns its draw calls.
    /// Draw calls reading an image the interface never gave, the scene's when it was not drawn, or a texture of the
    /// world still loading, are left out; so is everything if the frame did not fit in the GPU's buffers.
    pub(crate) fn draw(
        &self,
        encoder: &mut CommandEncoder,
        (target, size): (&TextureView, UVec2),
        frame: &UiFrame,
        textures: &GpuTextures,
        timer: &mut GpuTimer,
    ) -> u32 {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some(LABEL),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(wgpu::Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            timestamp_writes: timer.pass(LABEL),
            ..RenderPassDescriptor::default()
        });
        let is_complete = self.vertices.len() as usize == frame.vertices().len()
            && self.indices.len() as usize == frame.indices().len();
        if !is_complete {
            return 0;
        }
        pass.set_bind_group(0, &self.screen_group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice());
        pass.set_index_buffer(self.indices.slice(), IndexFormat::Uint32);
        let mut draws = 0;
        let mut alpha = None;
        for draw in frame.draws() {
            let (texture, texture_alpha) = match draw.texture {
                UiTexture::Image(id) => (self.images.get(id), Alpha::Premultiplied),
                UiTexture::Scene => (
                    self.scene.as_ref().map(SceneImage::bind_group),
                    Alpha::Premultiplied,
                ),
                UiTexture::Texture(handle) => match textures.binding(handle) {
                    TextureBinding::Ready(group) => (Some(group), Alpha::Straight),
                    TextureBinding::Loading | TextureBinding::Unknown => (None, Alpha::Straight),
                },
            };
            let Some(texture) = texture else {
                continue;
            };
            let Some((origin, extent)) = draw.clip.to_pixels(frame.pixels_per_point(), size) else {
                continue;
            };
            if alpha != Some(texture_alpha) {
                alpha = Some(texture_alpha);
                pass.set_pipeline(match texture_alpha {
                    Alpha::Premultiplied => &self.pipeline,
                    Alpha::Straight => &self.straight_pipeline,
                });
            }
            pass.set_scissor_rect(origin.x, origin.y, extent.x, extent.y);
            pass.set_bind_group(TEXTURE_GROUP, texture, &[]);
            pass.draw_indexed(draw.indices.clone(), draw.base_vertex, 0..1);
            draws += 1;
        }
        draws
    }
}

/// Whether a texture's colors are premultiplied by its alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alpha {
    /// They are: the interface's images, the scene's.
    Premultiplied,
    /// They are not: the world's textures, a sprite's albedo.
    Straight,
}

/// The UI pipeline drawing into images of `format`: triangles of [`UiVertex`], the window's size in group 0 of
/// `screen`, a texture in group 1 of `texture`, whose colors are as `alpha` says, blended over what is there with
/// colors premultiplied by alpha.
fn create_pipeline(
    device: &Device,
    format: TextureFormat,
    (screen, texture): (&BindGroupLayout, &BindGroupLayout),
    alpha: Alpha,
) -> RenderPipeline {
    let (shader, layout) = shader_and_layout(device, LABEL, SHADER, &[screen, texture]);
    // Into an sRGB image, the hardware encodes what the shader writes: the shader decodes its encoded colors first.
    let fragment = match (alpha, format.has_srgb_suffix()) {
        (Alpha::Premultiplied, true) => "fragment_main",
        (Alpha::Premultiplied, false) => "fragment_encoded",
        (Alpha::Straight, true) => "fragment_straight",
        (Alpha::Straight, false) => "fragment_straight_encoded",
    };
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(LABEL),
        layout: Some(&layout),
        vertex: VertexState {
            module: &shader,
            entry_point: Some("vertex_main"),
            compilation_options: PipelineCompilationOptions::default(),
            buffers: &[Some(VertexBufferLayout {
                array_stride: VERTEX_SIZE,
                step_mode: VertexStepMode::Vertex,
                attributes: &vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Unorm8x4],
            })],
        },
        primitive: PrimitiveState::default(),
        depth_stencil: None,
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module: &shader,
            entry_point: Some(fragment),
            compilation_options: PipelineCompilationOptions::default(),
            targets: &[Some(ColorTargetState {
                format,
                blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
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
    fn vertex_layout_matches_the_shader() {
        // Two `vec2<f32>` and four bytes, tightly packed.
        assert_eq!(VERTEX_SIZE, 20);
    }
}
