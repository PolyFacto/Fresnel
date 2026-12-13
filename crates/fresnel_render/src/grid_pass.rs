//! The grid an editor shows on its scene view ([`SceneGrid`], ADR 0077), blended over the frame's image after the
//! debug lines, under the silhouettes of what shows through: one triangle covering the screen, its fragment shader
//! finding where each pixel's ray meets the grid's plane, drawing the lines out to the view's edges, and comparing
//! the plane's depth with the G-buffer's, so that the grid shows faintly through what stands in front of it.

use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::Vec4;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, BlendState, Buffer, BufferBindingType, BufferDescriptor,
    BufferUsages, CommandEncoder, Device, Queue, RenderPipeline, ShaderStages, TextureFormat,
    TextureView,
};

use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_timer::GpuTimer;
use crate::screen_pass::{FRAGMENT_MAIN, ScreenPipeline, begin_overlay_pass, draw_screen_triangle};
use crate::view_uniform::{ViewUniform, with_view};

/// The pass, and its name in the GPU timings.
const LABEL: &str = "render.grid";
/// The triangle covering the screen, the G-buffer's reading, and the grid's fragment shader.
const SHADER: &str = with_view!(
    "shaders/screen_triangle.wgsl",
    "shaders/octahedral.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/grid.wgsl"
);
/// Where the shader reads the grid: after the view and the G-buffer.
const GRID_GROUP: u32 = GBUFFER_GROUP + 1;
/// Bytes of the grid in its buffer.
const GRID_SIZE: u64 = size_of::<GpuGrid>() as u64;

/// The grid an editor shows on the scene it draws in a panel: the lines between the cells of a horizontal plane,
/// out to the view's edges, brighter every ten cells and thinned out as the view zooms out, and the world's axes
/// through the origin, X red and Y green. It shows faintly through the sprites standing in front of the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneGrid {
    /// The plane's height, in meters.
    pub plane_m: f32,
    /// The side of a cell, in meters: cells are centered on its multiples, so that the lines lie half a cell from
    /// them. Nothing is drawn unless it is positive.
    pub step_m: f32,
}

/// The grid as the shader reads it (`Grid` in `shaders/grid.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GpuGrid {
    /// The plane's height, a cell's side, then unused.
    plane: Vec4,
}

/// The grid's pipeline and the buffer it reads.
pub(crate) struct GridPass {
    pipeline: RenderPipeline,
    buffer: Buffer,
    bind_group: BindGroup,
}

impl GridPass {
    /// The pass, reading `view` and `gbuffer`, drawing into images of `format`.
    pub(crate) fn new(
        device: &Device,
        (view, gbuffer): (&ViewUniform, &GBuffer),
        format: TextureFormat,
    ) -> Self {
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some(LABEL),
            size: GRID_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(GRID_SIZE),
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some(LABEL),
            layout: &layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        let pipeline = ScreenPipeline {
            label: LABEL,
            shader: SHADER,
            fragment: FRAGMENT_MAIN,
            bind_groups: &[view.layout(), gbuffer.layout(), &layout],
            formats: &[format],
            blend: Some(BlendState::ALPHA_BLENDING),
        }
        .create(device);
        Self {
            pipeline,
            buffer,
            bind_group,
        }
    }

    /// Records the pass blending `grid` over `image`, seen through `view` in front of what `gbuffer` holds;
    /// returns its draw calls: none for a grid without cells.
    pub(crate) fn record(
        &self,
        (encoder, timer, queue): (&mut CommandEncoder, &mut GpuTimer, &Queue),
        (view, gbuffer): (&ViewUniform, &GBuffer),
        grid: SceneGrid,
        image: &TextureView,
    ) -> u32 {
        if grid.step_m <= 0.0 {
            return 0;
        }
        let gpu_grid = GpuGrid {
            plane: Vec4::new(grid.plane_m, grid.step_m, 0.0, 0.0),
        };
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&gpu_grid));
        let mut pass = begin_overlay_pass(encoder, LABEL, image, timer.pass(LABEL));
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
        pass.set_bind_group(GRID_GROUP, &self.bind_group, &[]);
        draw_screen_triangle(&mut pass);
        1
    }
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
    fn grid_layout_matches_the_shader() {
        // One `vec4<f32>`.
        assert_eq!(GRID_SIZE, 16);
    }
}
