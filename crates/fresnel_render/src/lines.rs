//! Lines: segments between two world positions, drawn over the sprites, such as the debug
//! drawing of `fresnel_debug`.

use bytemuck::{Pod, Zeroable};
use fresnel_math::{IsoProjection, WorldPos};

use crate::pass::{create_instance_buffer, srgb_to_linear};
use crate::view::ViewUniform;

/// The vertices of the quad of a line, in a triangle strip.
const QUAD_VERTICES: u32 = 4;
/// The number of lines the instance buffer holds at first. It grows to the next power of two
/// when a frame draws more.
const INITIAL_INSTANCES: usize = 1024;
/// The most lines a frame draws: 32 MiB of instances, far below the size of a buffer every GPU
/// accepts. The lines after them are not drawn.
pub const MAX_LINES: usize = 1 << 20;
/// The label of the pass of the lines, of its pipeline and of its instance buffer.
const LABEL: &str = "lines";

/// A line between two world positions, drawn over the sprites.
///
/// It is projected by the isometric projection, as the sprites are, and drawn over everything,
/// without depth, 2 reference pixels wide: the lines draw what the sprites do not show, such as
/// the shapes of the physics. Its colour is in sRGB, as in an image, followed
/// by its opacity: `[255, 0, 0, 255]` is an opaque red.
///
/// ```
/// use fresnel_math::WorldPos;
/// use fresnel_render::Line;
///
/// let along_x = Line::new(WorldPos::ZERO, WorldPos::new(1.0, 0.0, 0.0), [255, 0, 0, 255]);
/// assert_eq!(along_x.to, WorldPos::new(1.0, 0.0, 0.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Where the line starts.
    pub from: WorldPos,
    /// Where the line ends.
    pub to: WorldPos,
    /// The colour of the line, in sRGB, then its opacity, from `0` to `255`.
    pub color: [u8; 4],
}

impl Line {
    /// A line from `from` to `to`, of colour `color`, in sRGB, then its opacity.
    #[must_use]
    pub fn new(from: WorldPos, to: WorldPos, color: [u8; 4]) -> Self {
        Self { from, to, color }
    }
}

/// A line as the shader reads it from the instance buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct LineInstance {
    /// The screen position of the start of the line, in reference pixels.
    start: [f32; 2],
    /// The screen position of the end of the line, in reference pixels.
    end: [f32; 2],
    /// The colour of the line, in linear values, then its opacity, from `0.0` to `1.0`.
    color: [f32; 4],
}

impl LineInstance {
    /// The instance of `line`, projected by `projection`, or `None` if one of its ends is not
    /// finite.
    fn new(projection: &IsoProjection, line: &Line) -> Option<Self> {
        let start = projection.to_screen(line.from).0;
        let end = projection.to_screen(line.to).0;
        if !start.is_finite() || !end.is_finite() {
            return None;
        }
        let [red, green, blue, alpha] = line.color;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a colour channel from 0 to 1 is the same at the precision of `f32`"
        )]
        let color = [red, green, blue].map(|channel| srgb_to_linear(channel) as f32);
        Some(Self {
            start: start.to_array(),
            end: end.to_array(),
            color: [
                color[0],
                color[1],
                color[2],
                f32::from(alpha) / f32::from(u8::MAX),
            ],
        })
    }
}

/// Draws lines over what the passes before it drew, through the view of the frame.
pub(crate) struct LinePass {
    projection: IsoProjection,
    pipeline: wgpu::RenderPipeline,
    instance_buffer: wgpu::Buffer,
    /// How many instances the instance buffer holds.
    instance_capacity: usize,
    /// The instances of the lines of the frame, kept to reuse their memory.
    instances: Vec<LineInstance>,
    /// Whether a frame with more than [`MAX_LINES`] lines was already reported, so that it is
    /// logged once.
    warned_max: bool,
}

impl LinePass {
    /// The pass of the lines of a game whose art uses `projection`, drawing into targets of
    /// `target_format`, with the view given by bind groups of `view_layout`.
    pub(crate) fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        projection: IsoProjection,
        view_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("line.wgsl"));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(LABEL),
            bind_group_layouts: &[Some(view_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(LABEL),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<LineInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x2,
                        1 => Float32x2,
                        2 => Float32x4
                    ],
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
                    // The colours are not premultiplied.
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            projection,
            pipeline,
            instance_buffer: create_instance_buffer::<LineInstance>(
                device,
                LABEL,
                INITIAL_INSTANCES,
            ),
            instance_capacity: INITIAL_INSTANCES,
            instances: Vec::with_capacity(INITIAL_INSTANCES),
            warned_max: false,
        }
    }

    /// Projects `lines` and writes them to the instance buffer. A line with an end that is not
    /// finite is left out, and so are the lines after the first [`MAX_LINES`].
    pub(crate) fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, lines: &[Line]) {
        self.instances.clear();
        if lines.is_empty() {
            return;
        }
        fresnel_profile::zone!("prepare lines");
        if lines.len() > MAX_LINES && !self.warned_max {
            fresnel_log::warn!(
                "a frame draws {} lines: only the first {MAX_LINES} are drawn",
                lines.len()
            );
            self.warned_max = true;
        }
        self.instances.extend(
            lines[..lines.len().min(MAX_LINES)]
                .iter()
                .filter_map(|line| LineInstance::new(&self.projection, line)),
        );
        if self.instances.is_empty() {
            return;
        }
        if self.instances.len() > self.instance_capacity {
            self.instance_capacity = self.instances.len().next_power_of_two();
            self.instance_buffer =
                create_instance_buffer::<LineInstance>(device, LABEL, self.instance_capacity);
        }
        queue.write_buffer(
            &self.instance_buffer,
            0,
            bytemuck::cast_slice(&self.instances),
        );
    }

    /// Records the drawing of the lines prepared by [`prepare`](Self::prepare) into `target`,
    /// over what it holds, through `view`.
    pub(crate) fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        view: &ViewUniform,
    ) {
        if self.instances.is_empty() {
            return;
        }
        fresnel_profile::zone!("encode lines");
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(LABEL),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_vertex_buffer(0, self.instance_buffer.slice(..));
        let count = u32::try_from(self.instances.len())
            .expect("a frame draws fewer than 2^32 lines, which the GPU could not hold");
        pass.draw(0..QUAD_VERTICES, 0..count);
    }
}

#[cfg(test)]
mod tests {
    use fresnel_math::Vec2;

    use super::*;

    fn projection() -> IsoProjection {
        IsoProjection::new(Vec2::new(16.0, 8.0), 8.0)
    }

    #[test]
    fn ends_are_projected_to_the_screen() {
        let line = Line::new(
            WorldPos::new(1.0, 0.0, 0.0),
            WorldPos::new(0.0, 0.0, 1.0),
            [255, 255, 255, 255],
        );
        let instance = LineInstance::new(&projection(), &line).unwrap();
        assert_eq!(instance.start, [8.0, 4.0]);
        assert_eq!(instance.end, [0.0, -8.0]);
    }

    #[test]
    fn colour_is_linear_and_opacity_is_kept() {
        let line = Line::new(WorldPos::ZERO, WorldPos::ZERO, [255, 128, 0, 51]);
        let instance = LineInstance::new(&projection(), &line).unwrap();
        assert_eq!(instance.color[0], 1.0);
        assert!((instance.color[1] - 0.2158).abs() < 1e-4);
        assert_eq!(instance.color[2], 0.0);
        assert!((instance.color[3] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn line_with_an_end_not_finite_is_left_out() {
        let line = Line::new(
            WorldPos::new(f32::NAN, 0.0, 0.0),
            WorldPos::ZERO,
            [255, 255, 255, 255],
        );
        assert_eq!(LineInstance::new(&projection(), &line), None);
    }

    #[test]
    fn instance_matches_the_layout_of_the_shader() {
        assert_eq!(size_of::<LineInstance>(), 32);
    }

    #[test]
    fn shader_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(include_str!("line.wgsl")).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap();
    }
}
