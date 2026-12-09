//! What every pipeline of the passes reading the G-buffer starts from: its shader module and its layout.

use wgpu::{
    BindGroupLayout, Device, PipelineLayout, PipelineLayoutDescriptor, ShaderModule,
    ShaderModuleDescriptor, ShaderSource,
};

/// The module of the WGSL `shader` and the layout binding `bind_groups` from group 0, named `label`.
pub(crate) fn shader_and_layout(
    device: &Device,
    label: &str,
    shader: &str,
    bind_groups: &[&BindGroupLayout],
) -> (ShaderModule, PipelineLayout) {
    let module = device.create_shader_module(ShaderModuleDescriptor {
        label: Some(label),
        source: ShaderSource::Wgsl(shader.into()),
    });
    let bind_group_layouts: Vec<Option<&BindGroupLayout>> =
        bind_groups.iter().copied().map(Some).collect();
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &bind_group_layouts,
        immediate_size: 0,
    });
    (module, layout)
}
