//! Makes the frame's image: the light buffer through the [`Tonemapping`] (ADR 0045); or, as the debug view shows,
//! the lights per tile of the light culling or a layer of the G-buffer. Dithered, against bands in the 8-bit
//! surface's gradients.

use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::Vec3;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferDescriptor, BufferUsages, Device, Queue, RenderPass, RenderPipeline, ShaderStages,
    TextureFormat, TextureSampleType, TextureView, TextureViewDimension,
};

use crate::camera::CameraView;
use crate::exposure::Exposure;
use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_lights::{GpuLights, lights_entries, lights_layout_entries};
use crate::screen_pass::{ScreenPipeline, draw_screen_triangle};
use crate::tonemapping::Tonemapping;

/// The output shader: a triangle covering the screen, reading the light buffer, the tiles' lights or the G-buffer.
const SHADER: &str = concat!(
    include_str!("shaders/octahedral.wgsl"),
    include_str!("shaders/screen_triangle.wgsl"),
    include_str!("shaders/gbuffer.wgsl"),
    include_str!("shaders/light_tiles.wgsl"),
    include_str!("shaders/tonemapping.wgsl"),
    include_str!("shaders/output.wgsl")
);

/// Where the light buffer, the settings and the frame's lights are bound (`shaders/output.wgsl`), in group 0:
/// the lighting, the point lights (which the shader does not read) and the tiles' lists from
/// [`LIGHTS_BINDING`] on.
const LIGHT_BUFFER_BINDING: u32 = 0;
const SETTINGS_BINDING: u32 = 1;
const LIGHTS_BINDING: u32 = 2;

/// What the frame's image shows: the picture, the light alone, or a layer of the G-buffer, to check what sprites
/// fill it with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum OutputView {
    /// The lit picture.
    #[default]
    Picture,
    /// The light alone: the picture with white base colors and no emission.
    LightAlone,
    /// The lights each tile of the light culling lists, as a heat map over the picture in grey.
    LightsPerTile,
    /// The base color, unlit.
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
    /// Emitted light, under the exposure, through the tonemapper.
    Emission,
}

impl OutputView {
    /// Every view, in the order the debug key cycles through them (`SHOW_*` in `shaders/output.wgsl`).
    const ALL: [Self; 10] = [
        Self::Picture,
        Self::LightAlone,
        Self::LightsPerTile,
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
    /// The depth buffer's value at the camera's target.
    target_depth: f32,
    /// How much the depth buffer's value grows per meter along the view.
    depth_per_meter: f32,
    /// An [`OutputView::code`].
    shown: u32,
    /// [`Exposure::scale`]: what the emission view multiplies emission by.
    exposure: f32,
    /// A [`Tonemapping::code`].
    tonemapping: u32,
}

/// Bytes of the settings in their buffer.
const SETTINGS_SIZE: u64 = size_of::<OutputSettings>() as u64;

/// The output pipeline, its settings, and the bind group reading the light buffer and the frame's lights.
pub(crate) struct OutputPass {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    settings: Buffer,
    /// The light buffer, the settings and the frame's lights: made again whenever the light buffer or the
    /// lights' buffers are.
    bind_group: BindGroup,
    shown: OutputView,
}

impl OutputPass {
    /// The pass drawing into images of `format`, from `light_buffer`, `lights` and `gbuffer`.
    pub(crate) fn new(
        device: &Device,
        format: TextureFormat,
        light_buffer: &TextureView,
        lights: &GpuLights,
        gbuffer: &GBuffer,
    ) -> Self {
        let layout = create_layout(device);
        let settings = device.create_buffer(&BufferDescriptor {
            label: Some("render.output"),
            size: SETTINGS_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = create_bind_group(device, &layout, light_buffer, &settings, lights);
        let pipeline = ScreenPipeline {
            label: "render.output",
            shader: SHADER,
            bind_groups: &[&layout, gbuffer.layout()],
            format,
        }
        .create(device);
        Self {
            pipeline,
            layout,
            settings,
            bind_group,
            shown: OutputView::default(),
        }
    }

    /// Reads `light_buffer` and `lights`, one of them made again.
    pub(crate) fn bind(&mut self, device: &Device, light_buffer: &TextureView, lights: &GpuLights) {
        self.bind_group =
            create_bind_group(device, &self.layout, light_buffer, &self.settings, lights);
    }

    /// Shows the next view of [`OutputView`]; returns it.
    #[cfg(feature = "dev")]
    pub(crate) fn show_next(&mut self) -> OutputView {
        self.shown = self.shown.next();
        self.shown
    }

    /// Sets the frame's settings: the depth seen through `camera`, looking at `target`, the `exposure` and the
    /// `tonemapping`.
    pub(crate) fn prepare(
        &self,
        queue: &Queue,
        camera: &CameraView,
        target: Vec3,
        exposure: Exposure,
        tonemapping: Tonemapping,
    ) {
        let settings = OutputSettings {
            target_depth: camera.clip_depth(target),
            depth_per_meter: camera.clip_depth_per_meter(),
            shown: self.shown.code(),
            exposure: exposure.scale(),
            tonemapping: tonemapping.code(),
        };
        queue.write_buffer(&self.settings, 0, bytemuck::bytes_of(&settings));
    }

    /// Draws the frame's image into `pass`, from the light buffer or `gbuffer`: one draw call.
    pub(crate) fn draw(&self, pass: &mut RenderPass<'_>, gbuffer: &GBuffer) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
        draw_screen_triangle(pass);
    }
}

/// How the output shader declares the light buffer, its settings and the frame's lights.
fn create_layout(device: &Device) -> BindGroupLayout {
    let [lighting, point_lights, tiles] = lights_layout_entries(
        LIGHTS_BINDING,
        ShaderStages::FRAGMENT,
        BufferBindingType::Storage { read_only: true },
    );
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("render.output"),
        entries: &[
            BindGroupLayoutEntry {
                binding: LIGHT_BUFFER_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: SETTINGS_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(SETTINGS_SIZE),
                },
                count: None,
            },
            lighting,
            point_lights,
            tiles,
        ],
    })
}

/// The bind group giving `light_buffer`, `settings` and `lights` to the output shader.
fn create_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    light_buffer: &TextureView,
    settings: &Buffer,
    lights: &GpuLights,
) -> BindGroup {
    let [lighting, point_lights, tiles] = lights_entries(LIGHTS_BINDING, lights);
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("render.output"),
        layout,
        entries: &[
            BindGroupEntry {
                binding: LIGHT_BUFFER_BINDING,
                resource: BindingResource::TextureView(light_buffer),
            },
            BindGroupEntry {
                binding: SETTINGS_BINDING,
                resource: settings.as_entire_binding(),
            },
            lighting,
            point_lights,
            tiles,
        ],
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
        // Two `f32`, a `u32`, an `f32` and a `u32`, packed.
        assert_eq!(SETTINGS_SIZE, 20);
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
        assert_eq!(view.next(), OutputView::Picture, "back to the picture");
    }
}
