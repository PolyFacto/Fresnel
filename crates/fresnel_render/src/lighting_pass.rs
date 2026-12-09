//! Lights the G-buffer (ADR 0043): each pixel under the frame's lights, physically based, into the light buffer,
//! an HDR image multiplied by the exposure.

use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::{UVec2, Vec3, Vec4};
use fresnel_core::profile_set;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, Buffer, BufferAddress, BufferBindingType, BufferDescriptor,
    BufferUsages, Device, Queue, RenderPass, RenderPipeline, ShaderStages, TextureFormat,
    TextureView,
};

use crate::clear_color::ClearColor;
use crate::color::Color;
use crate::exposure::Exposure;
use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::light::AmbientLight;
use crate::light_list::{GpuPointLight, LightList, MAX_POINT_LIGHTS};
use crate::render_target::RenderTarget;
use crate::screen_pass::{ScreenPipeline, draw_screen_triangle};
use crate::view_uniform::{ViewUniform, with_view};

/// The lighting shader: a triangle covering the screen, reading the G-buffer.
const SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/lighting.wgsl"
);

/// The light buffer: the lit image, multiplied by the exposure so that its values stay near those shown, where
/// three 11- and 10-bit floats keep 2 to 3 % of each (ADR 0043).
pub(crate) const LIGHT_BUFFER: RenderTarget = RenderTarget {
    label: "render.light_buffer",
    format: TextureFormat::Rg11b10Ufloat,
};

/// Where the shader binds the frame's lighting and point lights (`shaders/lighting.wgsl`), after the view and the
/// G-buffer.
const LIGHTING_GROUP: u32 = GBUFFER_GROUP + 1;

/// The frame's lighting as the shader reads it (`Lighting` in `shaders/lighting.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct GpuLighting {
    /// Towards the directional light; `w` unused.
    sun_direction: Vec4,
    /// Illuminance of a surface facing the directional light, lux, per color component; zero without one.
    sun_illuminance: Vec4,
    /// Illuminance of a surface facing up, from the sky, lux.
    sky_illuminance: Vec4,
    /// Illuminance of a surface facing down, from the ground, lux.
    ground_illuminance: Vec4,
    /// Where nothing was drawn, linear, as shown.
    clear_color: Vec4,
    /// [`Exposure::scale`].
    exposure: f32,
    point_light_count: u32,
    /// Not 0: base colors taken as white and emission left out.
    shows_light_alone: u32,
    /// Pads the lighting to whole `vec4`s.
    padding: u32,
}

impl GpuLighting {
    /// The frame's `lights` under `exposure`, `point_light_count` of them in the buffer, with `clear_color` where
    /// nothing was drawn.
    fn new(
        lights: &LightList,
        exposure: Exposure,
        clear_color: ClearColor,
        point_light_count: u32,
    ) -> Self {
        let (sun_direction, sun_illuminance) = lights.sun().map_or((Vec3::Z, Vec3::ZERO), |sun| {
            (sun.direction(), illuminance(sun.color, sun.illuminance_lux))
        });
        let AmbientLight {
            sky,
            ground,
            illuminance_lux,
        } = *lights.ambient();
        Self {
            sun_direction: sun_direction.extend(0.0),
            sun_illuminance: sun_illuminance.extend(0.0),
            sky_illuminance: illuminance(sky, illuminance_lux).extend(0.0),
            ground_illuminance: illuminance(ground, illuminance_lux).extend(0.0),
            clear_color: clear_color.0.to_vec4(),
            exposure: exposure.scale(),
            point_light_count,
            shows_light_alone: 0,
            padding: 0,
        }
    }
}

/// The illuminance of light of `color` giving `lux`, per color component.
fn illuminance(color: Color, lux: f32) -> Vec3 {
    color.to_vec3() * lux
}

/// Bytes of the lighting in its buffer.
const LIGHTING_SIZE: BufferAddress = size_of::<GpuLighting>() as BufferAddress;
/// Bytes of a point light in the lights' buffer.
const POINT_LIGHT_SIZE: BufferAddress = size_of::<GpuPointLight>() as BufferAddress;

/// The lighting pipeline, the light buffer it draws into, and the buffers of the frame's lights.
pub(crate) struct LightingPass {
    pipeline: RenderPipeline,
    /// The light buffer, the G-buffer's size.
    target: TextureView,
    lighting: Buffer,
    point_lights: Buffer,
    /// The lighting and the point lights, bound as [`LIGHTING_GROUP`].
    bind_group: BindGroup,
    /// Whether base colors are taken as white and emission left out.
    shows_light_alone: bool,
}

impl LightingPass {
    /// The pass lighting `gbuffer` through the camera of `view`, into a light buffer of the G-buffer's size.
    pub(crate) fn new(device: &Device, view: &ViewUniform, gbuffer: &GBuffer) -> Self {
        let layout = create_layout(device);
        let lighting = create_buffer(device, LIGHTING_SIZE, BufferUsages::UNIFORM);
        let point_lights = create_buffer(
            device,
            POINT_LIGHT_SIZE * MAX_POINT_LIGHTS as BufferAddress,
            BufferUsages::STORAGE,
        );
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("render.lighting"),
            layout: &layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: lighting.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: point_lights.as_entire_binding(),
                },
            ],
        });
        let pipeline = ScreenPipeline {
            label: "render.lighting",
            shader: SHADER,
            bind_groups: &[view.layout(), gbuffer.layout(), &layout],
            format: LIGHT_BUFFER.format,
        }
        .create(device);
        Self {
            pipeline,
            target: LIGHT_BUFFER.create(device, gbuffer.size()),
            lighting,
            point_lights,
            bind_group,
            shows_light_alone: false,
        }
    }

    /// Makes the light buffer again at `size` physical pixels, the G-buffer's new size.
    pub(crate) fn resize(&mut self, device: &Device, size: UVec2) {
        self.target = LIGHT_BUFFER.create(device, size);
    }

    /// The light buffer, which the pass draws into.
    pub(crate) fn target(&self) -> &TextureView {
        &self.target
    }

    /// Takes base colors as white and leaves emission out, to show the light alone, or not.
    #[cfg(feature = "dev")]
    pub(crate) fn show_light_alone(&mut self, shows_light_alone: bool) {
        self.shows_light_alone = shows_light_alone;
    }

    /// Copies the frame's `lights` to the GPU, under `exposure`, with `clear_color` where nothing was drawn.
    pub(crate) fn prepare(
        &self,
        queue: &Queue,
        lights: &LightList,
        exposure: Exposure,
        clear_color: ClearColor,
    ) {
        let point_lights = lights.point_lights();
        let count = u32::try_from(point_lights.len()).expect("at most `MAX_POINT_LIGHTS`");
        profile_set!("render.lights", u64::from(count));
        if !point_lights.is_empty() {
            queue.write_buffer(&self.point_lights, 0, bytemuck::cast_slice(point_lights));
        }
        let lighting = GpuLighting {
            shows_light_alone: u32::from(self.shows_light_alone),
            ..GpuLighting::new(lights, exposure, clear_color, count)
        };
        queue.write_buffer(&self.lighting, 0, bytemuck::bytes_of(&lighting));
    }

    /// Lights `gbuffer` into `pass`, which draws into the light buffer: one draw call.
    pub(crate) fn draw(&self, pass: &mut RenderPass<'_>, view: &ViewUniform, gbuffer: &GBuffer) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
        pass.set_bind_group(LIGHTING_GROUP, &self.bind_group, &[]);
        draw_screen_triangle(pass);
    }
}

/// How the lighting shader declares the frame's lighting (a uniform) and point lights (read-only storage).
fn create_layout(device: &Device) -> BindGroupLayout {
    let buffer = |binding, ty, size| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: NonZeroU64::new(size),
        },
        count: None,
    };
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("render.lighting"),
        entries: &[
            buffer(0, BufferBindingType::Uniform, LIGHTING_SIZE),
            buffer(
                1,
                BufferBindingType::Storage { read_only: true },
                POINT_LIGHT_SIZE,
            ),
        ],
    })
}

/// A buffer of `size` bytes, used as `usage`, which the frame's data are copied into.
fn create_buffer(device: &Device, size: BufferAddress, usage: BufferUsages) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some("render.lighting"),
        size,
        usage: usage | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light::DirectionalLight;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shader_compiles() {
        assert_shader_is_valid(SHADER);
    }

    #[test]
    fn layouts_match_the_shader() {
        // Five `vec4<f32>`, an `f32` and two `u32`, padded to a whole `vec4`.
        assert_eq!(LIGHTING_SIZE, 96);
        // A `vec3<f32>` and an `f32`, then a `vec3<f32>` padded to a whole `vec4`.
        assert_eq!(POINT_LIGHT_SIZE, 32);
    }

    #[test]
    fn the_light_buffer_holds_four_bytes_a_pixel() {
        assert_eq!(LIGHT_BUFFER.format.block_copy_size(None), Some(4));
    }

    #[test]
    fn lights_reach_the_gpu_in_lux() {
        let lights = LightList::default();
        let lighting = GpuLighting::new(&lights, Exposure::default(), ClearColor::default(), 0);
        assert_eq!(lighting.sun_illuminance, Vec4::ZERO, "no sun");
        let ambient = AmbientLight::default();
        assert_eq!(
            lighting.sky_illuminance.truncate(),
            Vec3::splat(ambient.illuminance_lux)
        );

        let sun = DirectionalLight {
            color: Color::new(1.0, 0.5, 0.0),
            illuminance_lux: 100.0,
            ..DirectionalLight::default()
        };
        assert_eq!(
            illuminance(sun.color, sun.illuminance_lux),
            Vec3::new(100.0, 50.0, 0.0)
        );
    }
}
