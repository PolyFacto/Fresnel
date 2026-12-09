//! Makes the frame's image from the G-buffer: its base color, unlit, until lighting
//! ([issue #77](https://github.com/PolyFacto/Fresnel/issues/77)); or one of its layers, as the debug view shows.

use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::{Vec3, Vec4};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites, Device, FragmentState,
    MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor, PrimitiveState, Queue,
    RenderPass, RenderPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor, ShaderSource,
    ShaderStages, TextureFormat, TextureSampleType, TextureViewDimension, VertexState,
};

use crate::camera::CameraView;
use crate::clear_color::ClearColor;
use crate::gbuffer::{COLOR_TARGET_COUNT, GBuffer};

/// The output shader: a triangle covering the screen, reading the G-buffer.
const SHADER: &str = concat!(
    include_str!("shaders/octahedral.wgsl"),
    include_str!("shaders/output.wgsl")
);

/// Corners of the triangle covering the screen.
const SCREEN_TRIANGLE_CORNERS: u32 = 3;

/// Where the depth buffer and the settings are bound (`shaders/output.wgsl`), after the color targets.
const DEPTH_BINDING: u32 = COLOR_TARGET_COUNT as u32;
const SETTINGS_BINDING: u32 = DEPTH_BINDING + 1;

/// What the frame's image shows: the picture, or a layer of the G-buffer, to check what sprites fill it with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum OutputView {
    /// The base color, unlit: the picture until lighting comes.
    #[default]
    Albedo,
    /// The world-space normals, X, Y and Z as red, green and blue (0.5 for 0).
    Normal,
    /// The depth along the view: lighter is nearer, a contour line every meter.
    Depth,
    /// Roughness: black is polished, white is matte.
    Roughness,
    /// Metallic: white is metal.
    Metallic,
    /// Ambient occlusion: black is fully occluded.
    AmbientOcclusion,
    /// Emitted light.
    Emission,
}

impl OutputView {
    /// Every view, in the order the debug key cycles through them (`SHOW_*` in `shaders/output.wgsl`).
    const ALL: [Self; 7] = [
        Self::Albedo,
        Self::Normal,
        Self::Depth,
        Self::Roughness,
        Self::Metallic,
        Self::AmbientOcclusion,
        Self::Emission,
    ];

    /// The view after this one, back to the first after the last.
    #[cfg(any(feature = "dev", test))]
    pub(crate) fn next(self) -> Self {
        Self::ALL[(self.code() as usize + 1) % Self::ALL.len()]
    }

    /// The view's number, as the shader reads it.
    fn code(self) -> u32 {
        Self::ALL
            .iter()
            .position(|view| *view == self)
            .expect("every view is listed") as u32
    }
}

/// The settings of the output shader (`Settings` in `shaders/output.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct OutputSettings {
    /// Where nothing was drawn, linear; `w` unused.
    clear_color: Vec4,
    /// The depth buffer's value at the camera's target.
    target_depth: f32,
    /// How much the depth buffer's value grows per meter along the view.
    depth_per_meter: f32,
    /// An [`OutputView::code`].
    shown: u32,
    /// Pads the settings to a whole `vec4`.
    padding: u32,
}

/// Bytes of the settings in their buffer.
const SETTINGS_SIZE: u64 = size_of::<OutputSettings>() as u64;

/// The output pipeline, its settings, and the bind group reading the G-buffer.
pub(crate) struct OutputPass {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    settings: Buffer,
    /// The G-buffer's textures and the settings: made again whenever the G-buffer is.
    bind_group: BindGroup,
    shown: OutputView,
}

impl OutputPass {
    /// The pass drawing into images of `format`, from `gbuffer`.
    pub(crate) fn new(device: &Device, format: TextureFormat, gbuffer: &GBuffer) -> Self {
        let layout = create_layout(device);
        let settings = device.create_buffer(&BufferDescriptor {
            label: Some("render.output"),
            size: SETTINGS_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = create_bind_group(device, &layout, gbuffer, &settings);
        Self {
            pipeline: create_pipeline(device, format, &layout),
            layout,
            settings,
            bind_group,
            shown: OutputView::default(),
        }
    }

    /// Reads `gbuffer`, made again at a new size.
    pub(crate) fn bind(&mut self, device: &Device, gbuffer: &GBuffer) {
        self.bind_group = create_bind_group(device, &self.layout, gbuffer, &self.settings);
    }

    /// Shows the next view of [`OutputView`]; returns it.
    #[cfg(feature = "dev")]
    pub(crate) fn show_next(&mut self) -> OutputView {
        self.shown = self.shown.next();
        self.shown
    }

    /// Sets the frame's settings: `clear_color` where nothing was drawn, the depth seen through `camera`,
    /// looking at `target`.
    pub(crate) fn prepare(
        &self,
        queue: &Queue,
        clear_color: ClearColor,
        camera: &CameraView,
        target: Vec3,
    ) {
        let settings = OutputSettings {
            clear_color: clear_color.0.to_vec4(),
            target_depth: camera.clip_depth(target),
            depth_per_meter: camera.clip_depth_per_meter(),
            shown: self.shown.code(),
            padding: 0,
        };
        queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&settings));
    }

    /// Draws the frame's image into `pass`: one draw call.
    pub(crate) fn draw(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..SCREEN_TRIANGLE_CORNERS, 0..1);
    }
}

/// How the output shader declares the G-buffer and its settings.
fn create_layout(device: &Device) -> BindGroupLayout {
    let target = |binding, sample_type| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let mut entries: Vec<BindGroupLayoutEntry> = (0..DEPTH_BINDING)
        .map(|binding| target(binding, TextureSampleType::Float { filterable: false }))
        .collect();
    entries.push(target(DEPTH_BINDING, TextureSampleType::Depth));
    entries.push(BindGroupLayoutEntry {
        binding: SETTINGS_BINDING,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: NonZeroU64::new(SETTINGS_SIZE),
        },
        count: None,
    });
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("render.output"),
        entries: &entries,
    })
}

/// The bind group giving `gbuffer` and `settings` to the output shader.
fn create_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    gbuffer: &GBuffer,
    settings: &Buffer,
) -> BindGroup {
    let mut entries: Vec<BindGroupEntry> = gbuffer
        .colors()
        .iter()
        .chain([gbuffer.depth()])
        .zip(0..)
        .map(|(view, binding)| BindGroupEntry {
            binding,
            resource: BindingResource::TextureView(view),
        })
        .collect();
    entries.push(BindGroupEntry {
        binding: SETTINGS_BINDING,
        resource: settings.as_entire_binding(),
    });
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("render.output"),
        layout,
        entries: &entries,
    })
}

/// The output pipeline, drawing into images of `format`.
fn create_pipeline(
    device: &Device,
    format: TextureFormat,
    layout: &BindGroupLayout,
) -> RenderPipeline {
    let shader = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("render.output"),
        source: ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("render.output"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("render.output"),
        layout: Some(&pipeline_layout),
        vertex: VertexState {
            module: &shader,
            entry_point: Some("vertex_main"),
            compilation_options: PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: PrimitiveState::default(),
        depth_stencil: None,
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module: &shader,
            entry_point: Some("fragment_main"),
            compilation_options: PipelineCompilationOptions::default(),
            targets: &[Some(ColorTargetState {
                format,
                blend: None,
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
    fn settings_layout_matches_the_shader() {
        // A `vec4<f32>`, two `f32` and a `u32`, padded to a whole `vec4`.
        assert_eq!(SETTINGS_SIZE, 32);
    }

    #[test]
    fn the_views_cycle_through_every_layer_from_the_picture() {
        let mut view = OutputView::default();
        let mut seen = vec![view];
        for _ in 1..OutputView::ALL.len() {
            view = view.next();
            seen.push(view);
        }
        assert_eq!(seen, OutputView::ALL);
        assert_eq!(view.next(), OutputView::Albedo, "back to the picture");
    }
}
