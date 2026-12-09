//! Draws the frame's sprites into the G-buffer: instanced quads, one draw call per batch of sprites sharing a
//! material.

use std::mem::size_of;
use std::time::Duration;

use fresnel_core::log::Level;
use fresnel_core::{log_every, profile_set};
use wgpu::{
    BindGroup, BindGroupLayout, BufferAddress, ColorTargetState, DepthStencilState, Device,
    FragmentState, MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, Queue, RenderPass, RenderPipeline, RenderPipelineDescriptor,
    ShaderModuleDescriptor, ShaderSource, VertexBufferLayout, VertexState, VertexStepMode,
    vertex_attr_array,
};

use crate::drawn_sprite::SpriteMaterial;
use crate::frame_buffer::{BufferContents, FrameVertexBuffer};
use crate::gbuffer::{color_target_states, depth_stencil_state};
use crate::gpu_pages::{GpuPages, PageBinding};
use crate::gpu_textures::{GpuTextures, TextureBinding};
use crate::sprite_list::{SpriteBatch, SpriteInstance, SpriteList};
use crate::view_uniform::{ViewUniform, with_view};

/// The sprite shader: textured quads facing the camera.
const SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/edge_offsets.wgsl",
    "shaders/sprites.wgsl"
);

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

/// What a sprite pipeline draws, and into what.
pub(crate) struct SpriteOutput<'a> {
    /// Its name in graphics debuggers and GPU errors.
    pub(crate) label: &'a str,
    /// The fragment shader's entry point in `shaders/sprites.wgsl`.
    pub(crate) fragment_entry: &'a str,
    /// How the textures it reads are bound: group 1.
    pub(crate) textures: &'a BindGroupLayout,
    pub(crate) targets: &'a [Option<ColorTargetState>],
    pub(crate) depth_stencil: Option<DepthStencilState>,
}

/// The sprite pipelines filling the G-buffer, the GPU buffer the frame's sprites are copied into, and the frame's
/// batches.
pub(crate) struct SpritePass {
    /// Plain sprites: their texture, the default material.
    plain: RenderPipeline,
    /// Packed sprites: every layer of their page, with specular anti-aliasing.
    packed: RenderPipeline,
    /// Packed sprites without specular anti-aliasing.
    packed_unfiltered: RenderPipeline,
    /// Whether packed sprites are drawn with specular anti-aliasing.
    is_specular_filtered: bool,
    instances: FrameVertexBuffer<SpriteInstance>,
    /// The frame's batches, copied from the [`SpriteList`]: drawing reads no resource of the world.
    batches: Vec<SpriteBatch>,
}

impl SpritePass {
    /// The pass filling the G-buffer, reading the camera from `view`, plain sprites' textures from `textures`
    /// and packed sprites' pages from `pages`.
    pub(crate) fn new(
        device: &Device,
        view: &ViewUniform,
        textures: &GpuTextures,
        pages: &GpuPages,
    ) -> Self {
        let targets = color_target_states();
        let gbuffer_pipeline = |label, fragment_entry, layout| {
            create_sprite_pipeline(
                device,
                view.layout(),
                &SpriteOutput {
                    label,
                    fragment_entry,
                    textures: layout,
                    targets: &targets,
                    depth_stencil: Some(depth_stencil_state()),
                },
            )
        };
        Self {
            plain: gbuffer_pipeline("render.sprites.plain", "fragment_plain", textures.layout()),
            packed: gbuffer_pipeline("render.sprites.packed", "fragment_packed", pages.layout()),
            packed_unfiltered: gbuffer_pipeline(
                "render.sprites.packed",
                "fragment_packed_unfiltered",
                pages.layout(),
            ),
            is_specular_filtered: true,
            instances: FrameVertexBuffer::new(device, INSTANCES),
            batches: Vec::new(),
        }
    }

    /// Copies the frame's sprites to the GPU, and keeps its batches for [`draw`](Self::draw), packed sprites
    /// drawn with specular anti-aliasing if `is_specular_filtered`. Beyond the largest buffer the GPU accepts, the
    /// last sprites are left out, with a warning.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        list: &SpriteList,
        is_specular_filtered: bool,
    ) {
        self.is_specular_filtered = is_specular_filtered;
        let count = self.instances.write(device, queue, list.instances());
        profile_set!("render.sprites", u64::from(count));
        self.batches.clear();
        self.batches.extend(
            list.batches()
                .iter()
                .filter(|batch| batch.instances.start < count)
                .map(|batch| SpriteBatch {
                    material: batch.material,
                    instances: batch.instances.start..batch.instances.end.min(count),
                }),
        );
    }

    /// Draws the sprites [`prepare`](Self::prepare)d for the frame into `pass`, which fills the G-buffer;
    /// returns the draw calls made. Batches whose textures are still loading are left out; so are, with a
    /// warning, those naming a texture the renderer does not have. Pages a layer of which failed show the
    /// checkerboard.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        view: &ViewUniform,
        textures: &GpuTextures,
        pages: &GpuPages,
    ) -> u32 {
        if self.batches.is_empty() {
            return 0;
        }
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_vertex_buffer(0, self.instances.slice());
        let mut bound: Option<&RenderPipeline> = None;
        let mut draw_calls = 0;
        for batch in &self.batches {
            let Some((pipeline, bind_group)) = self.binding(batch.material, textures, pages) else {
                continue;
            };
            if !bound.is_some_and(|bound| std::ptr::eq(bound, pipeline)) {
                pass.set_pipeline(pipeline);
                bound = Some(pipeline);
            }
            pass.set_bind_group(1, bind_group, &[]);
            pass.draw(0..QUAD_CORNERS, batch.instances.clone());
            draw_calls += 1;
        }
        draw_calls
    }

    /// The pipeline and the textures sprites of `material` are drawn with; `None` while they load, or if the
    /// renderer does not have them (reported).
    fn binding<'a>(
        &'a self,
        material: SpriteMaterial,
        textures: &'a GpuTextures,
        pages: &'a GpuPages,
    ) -> Option<(&'a RenderPipeline, &'a BindGroup)> {
        match material {
            SpriteMaterial::Plain(texture) => match textures.binding(texture) {
                TextureBinding::Ready(bind_group) => Some((&self.plain, bind_group)),
                TextureBinding::Loading => None,
                TextureBinding::Unknown => {
                    log_every!(
                        UNKNOWN_TEXTURE_REPORT_INTERVAL,
                        Level::Warn,
                        "sprites name {texture:?}, which the `Assets<Texture>` resource of the world never gave: not drawn"
                    );
                    None
                }
            },
            SpriteMaterial::Packed(page) => match pages.binding(page) {
                PageBinding::Ready(bind_group) if self.is_specular_filtered => {
                    Some((&self.packed, bind_group))
                }
                PageBinding::Ready(bind_group) => Some((&self.packed_unfiltered, bind_group)),
                PageBinding::Failed => Some((&self.plain, textures.missing())),
                PageBinding::Loading => None,
            },
        }
    }
}

/// A sprite pipeline drawing `output`, with the view of `view_layout` (group 0): instanced quads of
/// [`SpriteInstance`]s. Draw [`QUAD_CORNERS`] vertices per instance.
pub(crate) fn create_sprite_pipeline(
    device: &Device,
    view_layout: &BindGroupLayout,
    output: &SpriteOutput<'_>,
) -> RenderPipeline {
    let shader = device.create_shader_module(ShaderModuleDescriptor {
        label: Some(output.label),
        source: ShaderSource::Wgsl(SHADER.into()),
    });
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(output.label),
        bind_group_layouts: &[Some(view_layout), Some(output.textures)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(output.label),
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
                    1 => Unorm16x4,
                    2 => Float32x2,
                    3 => Float32x2,
                    4 => Float32x2,
                    5 => Float32x2,
                    6 => Float32x2,
                    7 => Float32,
                ],
            })],
        },
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleStrip,
            ..PrimitiveState::default()
        },
        depth_stencil: output.depth_stencil.clone(),
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module: &shader,
            entry_point: Some(output.fragment_entry),
            compilation_options: PipelineCompilationOptions::default(),
            targets: output.targets,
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
        // A `vec3<f32>`, four 16-bit values, five `vec2<f32>` and an `f32`, tightly packed: a cache line.
        assert_eq!(INSTANCE_SIZE, 64);
    }
}
