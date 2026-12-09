//! Draws the frame's sprites: instanced quads, one draw call per batch of sprites sharing a texture.

use std::mem::size_of;
use std::time::Duration;

use fresnel_core::log::Level;
use fresnel_core::{log_every, profile_set};
use wgpu::{
    BindGroupLayout, BlendState, BufferAddress, ColorTargetState, ColorWrites, Device,
    FragmentState, MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, Queue, RenderPass, RenderPipeline, RenderPipelineDescriptor,
    ShaderModuleDescriptor, ShaderSource, TextureFormat, VertexBufferLayout, VertexState,
    VertexStepMode, vertex_attr_array,
};

use crate::frame_buffer::{BufferContents, FrameVertexBuffer};
use crate::gpu_textures::{GpuTextures, TextureBinding};
use crate::sprite_list::{SpriteBatch, SpriteInstance, SpriteList};
use crate::view_uniform::{ViewUniform, with_view};

/// The sprite shader: textured quads facing the camera.
const SHADER: &str = with_view!("shaders/sprites.wgsl");

/// The instance buffer: it starts at a thousand sprites.
const INSTANCES: BufferContents = BufferContents {
    label: "render.sprites",
    items: "sprites",
    initial_capacity: 1024,
    group_len: 1,
};

/// Corners of a sprite's quad, drawn as a triangle strip.
pub(crate) const QUAD_CORNERS: u32 = 4;

/// Bytes of a sprite in the instance buffer.
const INSTANCE_SIZE: BufferAddress = size_of::<SpriteInstance>() as BufferAddress;

/// Interval between two warnings that sprites name a texture the renderer does not have, which may repeat every
/// frame.
const UNKNOWN_TEXTURE_REPORT_INTERVAL: Duration = Duration::from_secs(1);

/// The sprite pipeline, the GPU buffer the frame's sprites are copied into, and the frame's batches.
pub(crate) struct SpritePass {
    pipeline: RenderPipeline,
    instances: FrameVertexBuffer<SpriteInstance>,
    /// The frame's batches, copied from the [`SpriteList`]: drawing reads no resource of the world.
    batches: Vec<SpriteBatch>,
}

impl SpritePass {
    /// The pass drawing into images of `format`, reading the camera from `view` and the textures from
    /// `textures`.
    pub(crate) fn new(
        device: &Device,
        format: TextureFormat,
        view: &ViewUniform,
        textures: &GpuTextures,
    ) -> Self {
        let pipeline = create_sprite_pipeline(
            device,
            format,
            view.layout(),
            textures.layout(),
            "render.sprites",
        );
        Self {
            pipeline,
            instances: FrameVertexBuffer::new(device, INSTANCES),
            batches: Vec::new(),
        }
    }

    /// Copies the frame's sprites to the GPU, and keeps its batches for [`draw`](Self::draw). Beyond the
    /// largest buffer the GPU accepts, the nearest sprites are left out, with a warning.
    pub(crate) fn prepare(&mut self, device: &Device, queue: &Queue, list: &SpriteList) {
        let count = self.instances.write(device, queue, list.instances());
        profile_set!("render.sprites", u64::from(count));
        self.batches.clear();
        self.batches.extend(
            list.batches()
                .iter()
                .filter(|batch| batch.instances.start < count)
                .map(|batch| SpriteBatch {
                    texture: batch.texture,
                    instances: batch.instances.start..batch.instances.end.min(count),
                }),
        );
    }

    /// Draws the sprites [`prepare`](Self::prepare)d for the frame into `pass`; returns the draw calls made.
    /// Batches whose texture is still loading are left out; so are, with a warning, those naming a texture the
    /// renderer does not have.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        view: &ViewUniform,
        textures: &GpuTextures,
    ) -> u32 {
        if self.batches.is_empty() {
            return 0;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_vertex_buffer(0, self.instances.slice());
        let mut draw_calls = 0;
        for batch in &self.batches {
            let texture = match textures.binding(batch.texture) {
                TextureBinding::Ready(texture) => texture,
                TextureBinding::Loading => continue,
                TextureBinding::Unknown => {
                    log_every!(
                        UNKNOWN_TEXTURE_REPORT_INTERVAL,
                        Level::Warn,
                        "sprites name {:?}, which the `Assets<Texture>` resource of the world never gave: not drawn",
                        batch.texture
                    );
                    continue;
                }
            };
            pass.set_bind_group(1, texture, &[]);
            pass.draw(0..QUAD_CORNERS, batch.instances.clone());
            draw_calls += 1;
        }
        draw_calls
    }
}

/// The sprite pipeline, labeled `label`, drawing into images of `format`: instanced quads of
/// [`SpriteInstance`]s, alpha blended, with the view of `view_layout` (group 0) and a texture of
/// `texture_layout` (group 1). Draw [`QUAD_CORNERS`] vertices per instance.
pub(crate) fn create_sprite_pipeline(
    device: &Device,
    format: TextureFormat,
    view_layout: &BindGroupLayout,
    texture_layout: &BindGroupLayout,
    label: &str,
) -> RenderPipeline {
    let shader = device.create_shader_module(ShaderModuleDescriptor {
        label: Some(label),
        source: ShaderSource::Wgsl(SHADER.into()),
    });
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(view_layout), Some(texture_layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: VertexState {
            module: &shader,
            entry_point: Some("vertex_main"),
            compilation_options: PipelineCompilationOptions::default(),
            buffers: &[Some(VertexBufferLayout {
                array_stride: INSTANCE_SIZE,
                step_mode: VertexStepMode::Instance,
                attributes: &vertex_attr_array![
                    0 => Float32x3,
                    1 => Float32x3,
                    2 => Float32x2,
                    3 => Float32x2,
                    4 => Float32x2,
                    5 => Float32x2,
                ],
            })],
        },
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleStrip,
            ..PrimitiveState::default()
        },
        depth_stencil: None,
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module: &shader,
            entry_point: Some("fragment_main"),
            compilation_options: PipelineCompilationOptions::default(),
            targets: &[Some(ColorTargetState {
                format,
                // Alpha not premultiplied, as `Texture` takes it.
                blend: Some(BlendState::ALPHA_BLENDING),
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
    fn instance_layout_matches_the_shader() {
        // Two `vec3<f32>` and four `vec2<f32>`, tightly packed.
        assert_eq!(INSTANCE_SIZE, 56);
    }
}
