//! Lights the G-buffer (ADR 0043): each pixel under the frame's lights, those its tile lists (ADR 0044),
//! physically based, kept off what the shadows say hides them (ADR 0053), into the light buffer, an HDR image
//! multiplied by the exposure.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupLayout, BindGroupLayoutDescriptor, Device, RenderPass,
    RenderPipeline, ShaderStages, TextureFormat, TextureView,
};

use crate::gbuffer::{GBUFFER_GROUP, GBuffer};
use crate::gpu_lights::{GpuLights, LightBuffer, lights_entries, lights_layout_entries};
use crate::render_target::RenderTarget;
use crate::screen_pass::{FRAGMENT_MAIN, ScreenPipeline, draw_screen_triangle};
use crate::view_uniform::{ViewUniform, with_view};

/// The lighting shader: a triangle covering the screen, reading the G-buffer, the tiles' lights and the shadows.
const SHADER: &str = with_view!(
    "shaders/octahedral.wgsl",
    "shaders/screen_triangle.wgsl",
    "shaders/gbuffer.wgsl",
    "shaders/light_tiles.wgsl",
    "shaders/shadow_settings.wgsl",
    "shaders/shadow_edges.wgsl",
    "shaders/shadow_mask.wgsl",
    "shaders/lighting.wgsl"
);

/// The light buffer: the lit image, multiplied by the exposure so that its values stay near those shown, where
/// three 11- and 10-bit floats keep 2 to 3 % of each (ADR 0043).
pub(crate) const LIGHT_BUFFER: RenderTarget = RenderTarget {
    label: "render.light_buffer",
    format: TextureFormat::Rg11b10Ufloat,
};

/// Where the shaders reading the frame's lights bind them (`shaders/lighting.wgsl`,
/// `shaders/light_culling.wgsl`), after the view and the G-buffer.
pub(crate) const LIGHTS_GROUP: u32 = GBUFFER_GROUP + 1;
/// Where the lighting binds the shadows (`SHADOW_MASK_GROUP` in `shaders/lighting.wgsl`), after the lights.
const SHADOW_MASK_GROUP: u32 = LIGHTS_GROUP + 1;

/// The lighting pipeline, the light buffer it draws into, and the bind group of the frame's lights.
pub(crate) struct LightingPass {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    /// The light buffer, the G-buffer's size.
    target: TextureView,
    /// The lighting, the point lights and the tiles' lists, bound as [`LIGHTS_GROUP`]: made again whenever their
    /// buffers are.
    bind_group: BindGroup,
}

impl LightingPass {
    /// The pass lighting `gbuffer` with `lights` through the camera of `view`, kept off what the shadows hide,
    /// read through `shadow_mask` (a [`ShadowPass::mask_layout`](crate::shadow_pass::ShadowPass::mask_layout)),
    /// into a light buffer of the G-buffer's size.
    pub(crate) fn new(
        device: &Device,
        view: &ViewUniform,
        gbuffer: &GBuffer,
        lights: &GpuLights,
        shadow_mask: &BindGroupLayout,
    ) -> Self {
        let layout = create_layout(device);
        let pipeline = ScreenPipeline {
            label: "render.lighting",
            shader: SHADER,
            fragment: FRAGMENT_MAIN,
            bind_groups: &[view.layout(), gbuffer.layout(), &layout, shadow_mask],
            formats: &[LIGHT_BUFFER.format],
            blend: None,
        }
        .create(device);
        Self {
            pipeline,
            bind_group: create_bind_group(device, &layout, lights),
            layout,
            target: LIGHT_BUFFER.create(device, gbuffer.size()),
        }
    }

    /// Makes the light buffer again at `size` physical pixels, the G-buffer's new size.
    pub(crate) fn resize(&mut self, device: &Device, size: UVec2) {
        self.target = LIGHT_BUFFER.create(device, size);
    }

    /// Reads `lights`, whose buffers were made again.
    pub(crate) fn bind(&mut self, device: &Device, lights: &GpuLights) {
        self.bind_group = create_bind_group(device, &self.layout, lights);
    }

    /// The light buffer, which the pass draws into.
    pub(crate) fn target(&self) -> &TextureView {
        &self.target
    }

    /// Lights `gbuffer` into `pass`, which draws into the light buffer, kept off what the shadows of
    /// `shadow_mask` (a [`ShadowPass::mask_group`](crate::shadow_pass::ShadowPass::mask_group)) hide: one draw
    /// call.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        view: &ViewUniform,
        gbuffer: &GBuffer,
        shadow_mask: &BindGroup,
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view.bind_group(), &[]);
        pass.set_bind_group(GBUFFER_GROUP, gbuffer.bind_group(), &[]);
        pass.set_bind_group(LIGHTS_GROUP, &self.bind_group, &[]);
        pass.set_bind_group(SHADOW_MASK_GROUP, shadow_mask, &[]);
        draw_screen_triangle(pass);
    }
}

/// The frame's lights the lighting shader reads, from binding 0 on (`shaders/lighting.wgsl`): the lights' records
/// and shapes, and the tiles' lists.
const LIGHT_BUFFERS: [LightBuffer; 4] = [
    LightBuffer::Lighting,
    LightBuffer::Lights,
    LightBuffer::Shapes,
    LightBuffer::Tiles { is_written: false },
];

/// How the lighting shader declares the frame's lights.
fn create_layout(device: &Device) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("render.lighting"),
        entries: &lights_layout_entries(0, ShaderStages::FRAGMENT, LIGHT_BUFFERS),
    })
}

/// The bind group giving `lights` to the lighting shader.
fn create_bind_group(device: &Device, layout: &BindGroupLayout, lights: &GpuLights) -> BindGroup {
    device.create_bind_group(&BindGroupDescriptor {
        label: Some("render.lighting"),
        layout,
        entries: &lights_entries(0, lights, LIGHT_BUFFERS),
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
    fn the_shadows_are_bound_where_the_shader_reads_them() {
        assert!(include_str!("shaders/lighting.wgsl").contains(&format!(
            "const SHADOW_MASK_GROUP: u32 = {SHADOW_MASK_GROUP}u;"
        )));
    }

    #[test]
    fn the_light_buffer_holds_four_bytes_a_pixel() {
        assert_eq!(LIGHT_BUFFER.format.block_copy_size(None), Some(4));
    }
}
