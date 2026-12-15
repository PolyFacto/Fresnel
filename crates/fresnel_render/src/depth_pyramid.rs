//! The depth pyramid (ADR 0084): the G-buffer's depth brought down to a chain of levels, each half the size of the
//! one before, each texel keeping the nearest depth of the pixels it stands for (`shaders/depth_pyramid.wgsl`). A
//! reflection's ray walks through it: a square it stays in front of is crossed in one stride, and the pixels are
//! read one by one only where the ray may meet something, so that it skips nothing however small.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, CommandEncoder, Device, Extent3d,
    RenderPipeline, ShaderStages, TextureDescriptor, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, TextureViewDimension,
};

use crate::gpu_timer::GpuTimer;
use crate::screen_pass::{ScreenPipeline, begin_screen_pass, draw_screen_triangle};

/// The pyramid's render passes, timed together. Also its name in the GPU timings.
pub(crate) const DEPTH_PYRAMID_PASS: &str = "render.reflections.depths";

/// The pyramid's shader: a triangle covering the level drawn into, reading the depth buffer or the level before.
const SHADER: &str = concat!(
    include_str!("shaders/screen_triangle.wgsl"),
    include_str!("shaders/depth_pyramid.wgsl")
);

/// The levels' format: a depth as fine as the depth buffer's (`DEPTH_FORMAT`), 4 bytes a texel.
const FORMAT: TextureFormat = TextureFormat::R32Float;

/// The most levels brought down: the coarsest then stands for squares of 64 pixels, which a ray crossing an empty
/// screen strides over a few at a time; coarser ones would save it nothing worth their passes.
const MOST_LEVELS: u32 = 6;

/// Where a step binds what it reads (`shaders/depth_pyramid.wgsl`), in group 0: the depth buffer for the first
/// level, the level before for the others.
const DEPTH_BINDING: u32 = 0;
const LEVEL_BINDING: u32 = 1;

/// How many levels a screen of `screen` pixels is brought down to: [`MOST_LEVELS`], or fewer for a screen so small
/// that halving its largest side reaches one texel before, and one at least.
fn level_count(screen: UVec2) -> u32 {
    let halvings = screen.max_element().max(1).ilog2();
    halvings.clamp(1, MOST_LEVELS)
}

/// The size of level `level` of the pyramid of a screen of `screen` pixels, texels: level 1 is half the screen
/// (rounded down, at least one texel), the first the pyramid holds; level 0 is the depth buffer itself.
fn level_size(screen: UVec2, level: u32) -> UVec2 {
    (screen >> level).max(UVec2::ONE)
}

/// The pipelines bringing the depth down, and how they bind what they read.
pub(crate) struct DepthPyramidStages {
    /// From the depth buffer to the first level.
    first: RenderPipeline,
    /// From a level to the next.
    next: RenderPipeline,
    depth_layout: BindGroupLayout,
    level_layout: BindGroupLayout,
}

impl DepthPyramidStages {
    pub(crate) fn new(device: &Device) -> Self {
        let depth_layout = source_layout(device, DEPTH_BINDING, TextureSampleType::Depth);
        let level_layout = source_layout(
            device,
            LEVEL_BINDING,
            TextureSampleType::Float { filterable: false },
        );
        let pipeline = |fragment, layout| {
            ScreenPipeline {
                label: DEPTH_PYRAMID_PASS,
                shader: SHADER,
                fragment,
                bind_groups: &[layout],
                formats: &[FORMAT],
                blend: None,
            }
            .create(device)
        };
        Self {
            first: pipeline("first_level", &depth_layout),
            next: pipeline("next_level", &level_layout),
            depth_layout,
            level_layout,
        }
    }
}

/// How a step's shader declares the texture it reads texel by texel, at `binding` of group 0.
fn source_layout(device: &Device, binding: u32, sample_type: TextureSampleType) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(DEPTH_PYRAMID_PASS),
        entries: &[BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type,
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

/// A level of the pyramid, and what the pass drawing it reads.
struct Level {
    target: TextureView,
    /// The depth buffer for the first level, the level before for the others.
    source: BindGroup,
}

/// The levels of a screen's depth, the finest first.
pub(crate) struct DepthPyramid {
    levels: Vec<Level>,
    /// Every level, as the rays' shader reads them: its mip `n` is level `n + 1`.
    whole: TextureView,
}

impl DepthPyramid {
    /// The pyramid of `depth`, the G-buffer's depth buffer, `screen` pixels.
    pub(crate) fn new(
        device: &Device,
        stages: &DepthPyramidStages,
        screen: UVec2,
        depth: &TextureView,
    ) -> Self {
        let count = level_count(screen);
        let finest = level_size(screen, 1);
        let texture = device.create_texture(&TextureDescriptor {
            label: Some(DEPTH_PYRAMID_PASS),
            size: Extent3d {
                width: finest.x,
                height: finest.y,
                depth_or_array_layers: 1,
            },
            mip_level_count: count,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let targets: Vec<TextureView> = (0..count)
            .map(|mip| {
                texture.create_view(&TextureViewDescriptor {
                    label: Some(DEPTH_PYRAMID_PASS),
                    base_mip_level: mip,
                    mip_level_count: Some(1),
                    ..TextureViewDescriptor::default()
                })
            })
            .collect();
        let source = |layout, binding, view| {
            device.create_bind_group(&BindGroupDescriptor {
                label: Some(DEPTH_PYRAMID_PASS),
                layout,
                entries: &[BindGroupEntry {
                    binding,
                    resource: BindingResource::TextureView(view),
                }],
            })
        };
        let sources: Vec<BindGroup> = (0..targets.len())
            .map(|index| match index.checked_sub(1) {
                None => source(&stages.depth_layout, DEPTH_BINDING, depth),
                Some(before) => source(&stages.level_layout, LEVEL_BINDING, &targets[before]),
            })
            .collect();
        Self {
            levels: targets
                .into_iter()
                .zip(sources)
                .map(|(target, source)| Level { target, source })
                .collect(),
            whole: texture.create_view(&TextureViewDescriptor::default()),
        }
    }

    /// Every level, for the shader walking rays through them: its mip `n` is the nearest depth of each square of
    /// `2^(n + 1)` pixels a side.
    pub(crate) fn levels(&self) -> &TextureView {
        &self.whole
    }

    /// Records into `encoder` the passes bringing the frame's depth down, timed together by `timer`; returns their
    /// draw calls.
    pub(crate) fn record(
        &self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        stages: &DepthPyramidStages,
    ) -> u32 {
        let count = self.levels.len();
        for (index, level) in self.levels.iter().enumerate() {
            let mut pass = begin_screen_pass(
                encoder,
                DEPTH_PYRAMID_PASS,
                &level.target,
                timer.span_pass(DEPTH_PYRAMID_PASS, index, count),
            );
            pass.set_pipeline(if index == 0 {
                &stages.first
            } else {
                &stages.next
            });
            pass.set_bind_group(0, &level.source, &[]);
            draw_screen_triangle(&mut pass);
        }
        count as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gbuffer::DEPTH_FORMAT;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shader_compiles() {
        assert_shader_is_valid(SHADER);
    }

    #[test]
    fn the_sources_are_bound_where_the_shader_reads_them() {
        let shader = include_str!("shaders/depth_pyramid.wgsl");
        assert!(shader.contains(&format!(
            "@group(0) @binding({DEPTH_BINDING})\nvar depth_source: texture_depth_2d;"
        )));
        assert!(shader.contains(&format!(
            "@group(0) @binding({LEVEL_BINDING})\nvar level_source: texture_2d<f32>;"
        )));
    }

    #[test]
    fn the_levels_halve_from_half_the_screen() {
        let screen = UVec2::new(1920, 1080);
        assert_eq!(level_count(screen), MOST_LEVELS);
        assert_eq!(level_size(screen, 1), UVec2::new(960, 540));
        assert_eq!(level_size(screen, 4), UVec2::new(120, 67));
        assert_eq!(level_size(screen, 6), UVec2::new(30, 16));
    }

    #[test]
    fn a_small_screen_has_the_levels_its_size_allows() {
        assert_eq!(level_count(UVec2::new(1, 1)), 1);
        assert_eq!(level_count(UVec2::new(3, 2)), 1);
        assert_eq!(level_count(UVec2::new(16, 9)), 4);
        assert_eq!(level_size(UVec2::new(16, 9), 4), UVec2::new(1, 1));
    }

    #[test]
    fn the_levels_are_as_fine_as_the_depth_buffer() {
        assert_eq!(
            FORMAT.block_copy_size(None),
            DEPTH_FORMAT.block_copy_size(None)
        );
    }
}
