//! Draws the frame's sprites into the G-buffer: instanced quads, one draw call per batch of sprites sharing a
//! material. Other passes draw them again with pipelines of their own (the shadows' hidden layer).

use std::mem::size_of;
use std::time::Duration;

use fresnel_core::log::Level;
use fresnel_core::{log_every, profile_set};
use wgpu::{
    BindGroup, BindGroupLayout, BufferAddress, BufferUsages, ColorTargetState, DepthStencilState,
    Device, FragmentState, MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, Queue, RenderPass, RenderPipeline, RenderPipelineDescriptor,
    ShaderModuleDescriptor, ShaderSource, VertexBufferLayout, VertexState, VertexStepMode,
    vertex_attr_array,
};

use crate::drawn_sprite::SpriteMaterial;
use crate::frame_buffer::{BufferContents, FrameBuffer};
use crate::gbuffer::{
    REFUSES_DECALS, TAKES_DECALS, color_target_states, gbuffer_depth_stencil_state,
};
use crate::gpu_pages::{GpuPages, PageBinding};
use crate::gpu_textures::{GpuTextures, TextureBinding};
use crate::sprite_list::{SpriteBatch, SpriteInstance, SpriteList};
use crate::view_uniform::{ViewUniform, with_view};

/// The sprite shader: textured quads facing the camera.
pub(crate) const SPRITE_SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/thickness.wgsl",
    "shaders/sprites.wgsl"
);

/// The instance buffer: it starts at a thousand sprites.
const INSTANCES: BufferContents = BufferContents {
    label: "render.sprites",
    items: "sprites",
    initial_capacity: 1024,
    group_len: 1,
    usage: BufferUsages::VERTEX,
};

/// The vertex entry point of the sprite shader: a corner of a sprite's quad, as [`SPRITE_SHADER`] places it.
pub(crate) const VERTEX_MAIN: &str = "vertex_main";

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
    /// Its shader: [`SPRITE_SHADER`], or one following it with fragment shaders of its own.
    pub(crate) shader: &'a str,
    /// The vertex shader's entry point: [`VERTEX_MAIN`] unless the shader places corners its own way.
    pub(crate) vertex_entry: &'a str,
    /// The fragment shader's entry point.
    pub(crate) fragment_entry: &'a str,
    /// How the textures it reads are bound: group 1.
    pub(crate) textures: &'a BindGroupLayout,
    /// How the shader's own groups are bound, if it has any: group 2 on.
    pub(crate) groups: &'a [&'a BindGroupLayout],
    pub(crate) targets: &'a [Option<ColorTargetState>],
    pub(crate) depth_stencil: Option<DepthStencilState>,
}

/// A pipeline of [`SpritePipelines`]: its name in graphics debuggers and GPU errors, its fragment shader's entry
/// point.
pub(crate) struct SpriteEntry<'a> {
    pub(crate) label: &'a str,
    pub(crate) fragment: &'a str,
}

/// What [`SpritePipelines`] draw, and into what.
pub(crate) struct SpritePipelinesShape<'a> {
    /// Their shader: [`SPRITE_SHADER`], or one following it with fragment shaders of its own.
    pub(crate) shader: &'a str,
    /// Their vertex shader's entry point: [`VERTEX_MAIN`] unless the shader places corners its own way.
    pub(crate) vertex: &'a str,
    pub(crate) plain: SpriteEntry<'a>,
    pub(crate) packed: SpriteEntry<'a>,
    /// How the shader's own groups are bound, if it has any: group 2 on.
    pub(crate) groups: &'a [&'a BindGroupLayout],
    pub(crate) targets: &'a [Option<ColorTargetState>],
    /// Their depth test, if they draw with one.
    pub(crate) depth_stencil: Option<DepthStencilState>,
}

/// The pipelines a pass draws the frame's sprites with: plain sprites, packed sprites.
pub(crate) struct SpritePipelines {
    /// Plain sprites: their texture.
    plain: RenderPipeline,
    /// Packed sprites: every layer of their page.
    packed: RenderPipeline,
}

impl SpritePipelines {
    /// The pipelines of `shape`, reading the camera from `view`, plain sprites' textures as `textures` binds them
    /// and packed sprites' pages as `pages` binds them.
    pub(crate) fn new(
        device: &Device,
        view: &ViewUniform,
        textures: &GpuTextures,
        pages: &GpuPages,
        shape: &SpritePipelinesShape<'_>,
    ) -> Self {
        let pipeline = |entry: &SpriteEntry<'_>, layout| {
            create_sprite_pipeline(
                device,
                view.layout(),
                &SpriteOutput {
                    label: entry.label,
                    shader: shape.shader,
                    vertex_entry: shape.vertex,
                    fragment_entry: entry.fragment,
                    textures: layout,
                    groups: shape.groups,
                    targets: shape.targets,
                    depth_stencil: shape.depth_stencil.clone(),
                },
            )
        };
        Self {
            plain: pipeline(&shape.plain, textures.layout()),
            packed: pipeline(&shape.packed, pages.layout()),
        }
    }
}

/// The sprite pipelines filling the G-buffer, the GPU buffer the frame's sprites are copied into, and the frame's
/// batches.
pub(crate) struct SpritePass {
    /// Plain sprites with the default material, packed sprites with every layer of their page.
    gbuffer: SpritePipelines,
    instances: FrameBuffer<SpriteInstance>,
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
        let gbuffer = SpritePipelines::new(
            device,
            view,
            textures,
            pages,
            &SpritePipelinesShape {
                shader: SPRITE_SHADER,
                vertex: VERTEX_MAIN,
                plain: SpriteEntry {
                    label: "render.sprites.plain",
                    fragment: "fragment_plain",
                },
                packed: SpriteEntry {
                    label: "render.sprites.packed",
                    fragment: "fragment_packed",
                },
                groups: &[],
                targets: &color_target_states(),
                depth_stencil: Some(gbuffer_depth_stencil_state()),
            },
        );
        Self {
            gbuffer,
            instances: FrameBuffer::new(device, INSTANCES),
            batches: Vec::new(),
        }
    }

    /// Copies the frame's sprites to the GPU, and keeps its batches for [`draw`](Self::draw). Beyond the
    /// largest buffer the GPU accepts, the last sprites are left out, with a warning.
    pub(crate) fn prepare(&mut self, device: &Device, queue: &Queue, list: &SpriteList) {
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

    /// The pipelines filling the G-buffer.
    pub(crate) fn gbuffer_pipelines(&self) -> &SpritePipelines {
        &self.gbuffer
    }
}

/// The frame's sprites, [`prepare`](SpritePass::prepare)d, and the textures they read: what a pass draws them from.
pub(crate) struct FrameSprites<'a> {
    pub(crate) sprites: &'a SpritePass,
    pub(crate) textures: &'a GpuTextures,
    pub(crate) pages: &'a GpuPages,
}

impl FrameSprites<'_> {
    /// Draws the sprites into `pass` with `pipelines`, reading the camera from `view`; returns the draw calls made.
    /// The groups of the pipelines' shader after the textures, if any, are bound by the caller. Batches whose
    /// textures are still loading are left out; so are, with a warning, those naming a texture the renderer does
    /// not have. Pages a layer of which failed show the checkerboard, as plain sprites.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        pipelines: &SpritePipelines,
        view: &ViewUniform,
    ) -> u32 {
        if self.sprites.batches.is_empty() {
            return 0;
        }
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_vertex_buffer(0, self.sprites.instances.slice());
        let mut bound: Option<&RenderPipeline> = None;
        let mut stencil = None;
        let mut draw_calls = 0;
        for batch in &self.sprites.batches {
            let Some((pipeline, bind_group)) = self.binding(pipelines, batch.material) else {
                continue;
            };
            if !bound.is_some_and(|bound| std::ptr::eq(bound, pipeline)) {
                pass.set_pipeline(pipeline);
                bound = Some(pipeline);
            }
            let batch_stencil = self.stencil(batch.material);
            if stencil != Some(batch_stencil) {
                pass.set_stencil_reference(batch_stencil);
                stencil = Some(batch_stencil);
            }
            pass.set_bind_group(1, bind_group, &[]);
            pass.draw(0..QUAD_CORNERS, batch.instances.clone());
            draw_calls += 1;
        }
        draw_calls
    }

    /// The stencil sprites of `material` leave in the G-buffer: [`TAKES_DECALS`] if decals land on them, which only
    /// packed sprites' pages may say (ADR 0081), else [`REFUSES_DECALS`]. Passes drawing into a depth buffer without
    /// stencil ignore it.
    fn stencil(&self, material: SpriteMaterial) -> u32 {
        match material {
            SpriteMaterial::Packed(page) if self.pages.takes_decals(page) => TAKES_DECALS,
            SpriteMaterial::Plain(_) | SpriteMaterial::Packed(_) => REFUSES_DECALS,
        }
    }

    /// The pipeline of `pipelines` and the textures sprites of `material` are drawn with; `None` while they load,
    /// or if the renderer does not have them (reported).
    fn binding<'a>(
        &'a self,
        pipelines: &'a SpritePipelines,
        material: SpriteMaterial,
    ) -> Option<(&'a RenderPipeline, &'a BindGroup)> {
        let (textures, pages) = (self.textures, self.pages);
        match material {
            SpriteMaterial::Plain(texture) => match textures.binding(texture) {
                TextureBinding::Ready(bind_group) => Some((&pipelines.plain, bind_group)),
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
                PageBinding::Ready(bind_group) => Some((&pipelines.packed, bind_group)),
                PageBinding::Failed => Some((&pipelines.plain, textures.missing())),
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
        source: ShaderSource::Wgsl(output.shader.into()),
    });
    let bind_group_layouts: Vec<Option<&BindGroupLayout>> = [view_layout, output.textures]
        .into_iter()
        .chain(output.groups.iter().copied())
        .map(Some)
        .collect();
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(output.label),
        bind_group_layouts: &bind_group_layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(output.label),
        layout: Some(&layout),
        vertex: VertexState {
            module: &shader,
            entry_point: Some(output.vertex_entry),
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
                    8 => Float32x3,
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
        assert_shader_is_valid(SPRITE_SHADER);
    }

    #[test]
    fn instance_layout_matches_the_shader() {
        // A `vec3<f32>`, four 16-bit values, five `vec2<f32>`, an `f32` and a `vec3<f32>`, tightly packed.
        assert_eq!(INSTANCE_SIZE, 76);
    }
}
