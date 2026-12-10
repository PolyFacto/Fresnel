//! The bloom's passes (ADR 0046): the light buffer brought down to a chain of levels, each half the size of the
//! one before, then back up, each level adding the coarser one blurred; the output blends the finest level with the
//! light buffer, before tonemapping.

use std::mem::size_of;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BlendComponent, BlendFactor,
    BlendOperation, BlendState, Buffer, BufferBinding, BufferBindingType, BufferDescriptor,
    BufferUsages, CommandEncoder, Device, Extent3d, FilterMode, LoadOp, Operations, Queue,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, Sampler, SamplerBindingType,
    ShaderStages, StoreOp, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType,
    TextureUsages, TextureView, TextureViewDescriptor, TextureViewDimension,
};

use crate::bloom::{Bloom, BloomResolution};
use crate::gpu_textures::create_sampler;
use crate::gpu_timer::GpuTimer;
use crate::lighting_pass::LIGHT_BUFFER;
use crate::screen_pass::{ScreenPipeline, draw_screen_triangle};

/// The bloom's render passes, timed together. Also its name in the GPU timings.
pub(crate) const BLOOM_PASS: &str = "render.bloom";

/// The bloom's shader: a triangle covering the level drawn into, reading the light buffer or another level.
const SHADER: &str = concat!(
    include_str!("shaders/screen_triangle.wgsl"),
    include_str!("shaders/filters.wgsl"),
    include_str!("shaders/bloom.wgsl")
);

/// The levels' format: the light buffer's, which keeps 2 to 3 % of each value in 4 bytes.
const FORMAT: TextureFormat = LIGHT_BUFFER.format;

/// Where a step's source, the sampler and the step's settings are bound (`shaders/bloom.wgsl`), in group 0.
const SOURCE_BINDING: u32 = 0;
const SAMPLER_BINDING: u32 = 1;
const STEP_BINDING: u32 = 2;

/// The settings of a step (`Step` in `shaders/bloom.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct StepSettings {
    /// The size of a texel of the level drawn into, in texture coordinates: 1 over its size in texels.
    target_texel: [f32; 2],
}

/// Bytes of a step's settings.
const STEP_SIZE: u64 = size_of::<StepSettings>() as u64;

/// Adds what the upsampling draws to what the level holds.
const ADD: BlendComponent = BlendComponent {
    src_factor: BlendFactor::One,
    dst_factor: BlendFactor::One,
    operation: BlendOperation::Add,
};

/// What the output needs to blend the bloom into the light buffer (`OutputSettings` in `output_pass.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BloomBlend {
    /// The share of the light spread, from 0 to 1: 0 when the bloom is off.
    pub(crate) intensity: f32,
    /// What turns the finest level, the sum of every level, into their average: 1 over their number.
    pub(crate) level_scale: f32,
}

/// The levels of the chain for a screen and settings: which level the finest is, how many there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ChainShape {
    /// The finest level's size, texels: the screen's halved [`BloomResolution::first_level`] times.
    finest: UVec2,
    /// Levels, from 1: each is half the size of the one before (rounded down, at least one texel).
    count: u32,
    /// The resolution of the finest level.
    resolution: BloomResolution,
}

impl ChainShape {
    /// The levels of `bloom` from `resolution` over a screen of `screen` pixels.
    fn new(screen: UVec2, bloom: &Bloom, resolution: BloomResolution) -> Self {
        let first = resolution.first_level();
        let finest = (screen >> first).max(UVec2::ONE);
        // Halving the largest side to one texel: as many levels as the size allows.
        let most = u32::BITS - finest.max_element().leading_zeros();
        Self {
            finest,
            count: (bloom.levels.max(first) - first + 1).min(most),
            resolution,
        }
    }

    /// The size of level `level`, from 0 (the finest), texels.
    fn level_size(self, level: u32) -> UVec2 {
        (self.finest >> level).max(UVec2::ONE)
    }
}

/// What a step does, and the pipeline it uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepKind {
    /// The light buffer brought down to the first level, at half its size.
    FirstHalf,
    /// The light buffer brought down to the first level, at a quarter of its size.
    FirstQuarter,
    /// The previous level brought down to the next.
    Down,
    /// The next level, blurred, added to the previous.
    Up,
}

/// A render pass of the bloom.
struct Step {
    kind: StepKind,
    /// The level drawn into.
    target: usize,
    /// What the step reads, the sampler, the target's settings.
    bind_group: BindGroup,
}

/// The pipelines of the steps.
struct Pipelines {
    first_half: RenderPipeline,
    first_quarter: RenderPipeline,
    down: RenderPipeline,
    up: RenderPipeline,
}

impl Pipelines {
    fn new(device: &Device, layout: &BindGroupLayout) -> Self {
        let create = |fragment, blend| {
            ScreenPipeline {
                label: BLOOM_PASS,
                shader: SHADER,
                fragment,
                bind_groups: &[layout],
                formats: &[FORMAT],
                blend,
            }
            .create(device)
        };
        Self {
            first_half: create("downsample_first", None),
            first_quarter: create("downsample_first_quarter", None),
            down: create("downsample_next", None),
            up: create(
                "upsample",
                Some(BlendState {
                    color: ADD,
                    alpha: ADD,
                }),
            ),
        }
    }

    fn of(&self, kind: StepKind) -> &RenderPipeline {
        match kind {
            StepKind::FirstHalf => &self.first_half,
            StepKind::FirstQuarter => &self.first_quarter,
            StepKind::Down => &self.down,
            StepKind::Up => &self.up,
        }
    }
}

/// The levels at one shape, and the steps drawing them, in order: down to the coarsest, then back up.
struct Chain {
    shape: ChainShape,
    /// Each level alone, the finest first.
    levels: Vec<TextureView>,
    steps: Vec<Step>,
}

impl Chain {
    /// The levels of `shape`, from `light_buffer`, the steps bound through `binding`.
    fn new(
        device: &Device,
        queue: &Queue,
        binding: &ChainBinding<'_>,
        light_buffer: &TextureView,
        shape: ChainShape,
    ) -> Self {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some(BLOOM_PASS),
            size: Extent3d {
                width: shape.finest.x,
                height: shape.finest.y,
                depth_or_array_layers: 1,
            },
            mip_level_count: shape.count,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let levels: Vec<TextureView> = (0..shape.count)
            .map(|level| {
                texture.create_view(&TextureViewDescriptor {
                    label: Some(BLOOM_PASS),
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..TextureViewDescriptor::default()
                })
            })
            .collect();
        let settings = binding.settings_buffer(device, queue, shape);
        let first = match shape.resolution {
            BloomResolution::Half => StepKind::FirstHalf,
            BloomResolution::Quarter => StepKind::FirstQuarter,
        };
        let count = levels.len();
        let downs = (0..count).map(|target| {
            let (kind, source) = match target {
                0 => (first, light_buffer),
                _ => (StepKind::Down, &levels[target - 1]),
            };
            (kind, target, source)
        });
        let ups = (0..count.saturating_sub(1))
            .rev()
            .map(|target| (StepKind::Up, target, &levels[target + 1]));
        let steps = downs
            .chain(ups)
            .map(|(kind, target, source)| Step {
                kind,
                target,
                bind_group: binding.bind_group(device, source, &settings, target),
            })
            .collect();
        Self {
            shape,
            levels,
            steps,
        }
    }
}

/// What the steps of every chain are bound with: their layout, the sampler, the settings' spacing.
struct ChainBinding<'a> {
    layout: &'a BindGroupLayout,
    sampler: &'a Sampler,
    /// Bytes between two levels' settings in their buffer: the GPU's alignment of uniform bindings.
    settings_stride: u64,
}

impl ChainBinding<'_> {
    /// The buffer of each level's settings, at [`settings_stride`](Self::settings_stride) apart, written.
    fn settings_buffer(&self, device: &Device, queue: &Queue, shape: ChainShape) -> Buffer {
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some(BLOOM_PASS),
            size: self.settings_stride * u64::from(shape.count),
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        for level in 0..shape.count {
            let settings = StepSettings {
                target_texel: (1.0 / shape.level_size(level).as_vec2()).to_array(),
            };
            queue.write_buffer(
                &buffer,
                self.settings_stride * u64::from(level),
                bytemuck::bytes_of(&settings),
            );
        }
        buffer
    }

    /// The bind group of a step reading `source` into level `target`, whose settings `settings` holds.
    fn bind_group(
        &self,
        device: &Device,
        source: &TextureView,
        settings: &Buffer,
        target: usize,
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some(BLOOM_PASS),
            layout: self.layout,
            entries: &[
                BindGroupEntry {
                    binding: SOURCE_BINDING,
                    resource: BindingResource::TextureView(source),
                },
                BindGroupEntry {
                    binding: SAMPLER_BINDING,
                    resource: BindingResource::Sampler(self.sampler),
                },
                BindGroupEntry {
                    binding: STEP_BINDING,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: settings,
                        offset: self.settings_stride * target as u64,
                        size: NonZeroU64::new(STEP_SIZE),
                    }),
                },
            ],
        })
    }
}

/// The bloom's pipelines, its levels at the window's size, and the settings of the frame.
pub(crate) struct BloomPass {
    pipelines: Pipelines,
    layout: BindGroupLayout,
    /// Blends the four nearest texels, stretches the edges: the steps' and the output's.
    sampler: Sampler,
    chain: Chain,
    bloom: Bloom,
    /// The resolution of the frame's bloom, `None` when the player turned it off.
    resolution: Option<BloomResolution>,
}

impl BloomPass {
    /// The bloom of `light_buffer`, `size` pixels, with the default settings.
    pub(crate) fn new(
        device: &Device,
        queue: &Queue,
        light_buffer: &TextureView,
        size: UVec2,
    ) -> Self {
        let layout = create_layout(device);
        let sampler = create_sampler(device, FilterMode::Linear);
        let bloom = Bloom::default();
        let resolution = BloomResolution::default();
        let chain = Chain::new(
            device,
            queue,
            &chain_binding(device, &layout, &sampler),
            light_buffer,
            ChainShape::new(size, &bloom, resolution),
        );
        Self {
            pipelines: Pipelines::new(device, &layout),
            layout,
            sampler,
            chain,
            bloom,
            resolution: Some(resolution),
        }
    }

    /// Takes the frame's `bloom` from `resolution` (`None`: off) over `light_buffer`, `size` pixels, which
    /// `is_light_buffer_remade` says was made again; makes the levels again when their shape changes or the light
    /// buffer was. Returns whether it did: the output must read the new finest level. Off, the levels are kept as
    /// they were, for when the bloom comes back.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        light_buffer: &TextureView,
        size: UVec2,
        (bloom, resolution): (Bloom, Option<BloomResolution>),
        is_light_buffer_remade: bool,
    ) -> bool {
        self.bloom = bloom;
        self.resolution = resolution;
        let resolution = resolution.unwrap_or(self.chain.shape.resolution);
        let shape = ChainShape::new(size, &bloom, resolution);
        if shape == self.chain.shape && !is_light_buffer_remade {
            return false;
        }
        self.chain = Chain::new(
            device,
            queue,
            &chain_binding(device, &self.layout, &self.sampler),
            light_buffer,
            shape,
        );
        true
    }

    /// The finest level, the sum of every level once the bloom is drawn: what the output blends.
    pub(crate) fn finest(&self) -> &TextureView {
        &self.chain.levels[0]
    }

    /// The sampler the output reads [`finest`](Self::finest) through.
    pub(crate) fn sampler(&self) -> &Sampler {
        &self.sampler
    }

    /// How the output blends the bloom of the frame.
    pub(crate) fn blend(&self) -> BloomBlend {
        BloomBlend {
            intensity: if self.is_active() {
                self.bloom.intensity.clamp(0.0, 1.0)
            } else {
                0.0
            },
            level_scale: 1.0 / self.chain.shape.count as f32,
        }
    }

    /// Records the bloom's passes into `encoder`, timed together by `timer`, unless the bloom is off; returns its
    /// draw calls.
    pub(crate) fn record(&self, encoder: &mut CommandEncoder, timer: &mut GpuTimer) -> u32 {
        if !self.is_active() {
            return 0;
        }
        let steps = &self.chain.steps;
        for (index, step) in steps.iter().enumerate() {
            // Levels brought down are drawn over entirely; brought up, they add to what they hold.
            let load = match step.kind {
                StepKind::Up => LoadOp::Load,
                _ => LoadOp::Clear(wgpu::Color::BLACK),
            };
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some(BLOOM_PASS),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &self.chain.levels[step.target],
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load,
                        store: StoreOp::Store,
                    },
                })],
                timestamp_writes: timer.span_pass(BLOOM_PASS, index, steps.len()),
                ..RenderPassDescriptor::default()
            });
            pass.set_pipeline(self.pipelines.of(step.kind));
            pass.set_bind_group(0, &step.bind_group, &[]);
            draw_screen_triangle(&mut pass);
        }
        steps.len() as u32
    }

    /// Whether the frame blooms: not turned off, with some intensity.
    fn is_active(&self) -> bool {
        self.resolution.is_some() && self.bloom.intensity > 0.0
    }
}

/// What the steps of `device` are bound with, through `layout` and `sampler`.
fn chain_binding<'a>(
    device: &Device,
    layout: &'a BindGroupLayout,
    sampler: &'a Sampler,
) -> ChainBinding<'a> {
    ChainBinding {
        layout,
        sampler,
        settings_stride: u64::from(device.limits().min_uniform_buffer_offset_alignment)
            .max(STEP_SIZE),
    }
}

/// How the bloom's shader declares a step's source, the sampler and the step's settings.
fn create_layout(device: &Device) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(BLOOM_PASS),
        entries: &[
            BindGroupLayoutEntry {
                binding: SOURCE_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: SAMPLER_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
            BindGroupLayoutEntry {
                binding: STEP_BINDING,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(STEP_SIZE),
                },
                count: None,
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use fresnel_core::math::Vec2;

    use super::*;
    use crate::view_uniform::assert_shader_is_valid;

    #[test]
    fn shader_compiles() {
        assert_shader_is_valid(SHADER);
    }

    #[test]
    fn step_settings_layout_matches_the_shader() {
        // A `vec2<f32>`.
        assert_eq!(STEP_SIZE, 8);
    }

    #[test]
    fn the_levels_halve_from_half_the_screen() {
        let shape = ChainShape::new(
            UVec2::new(1920, 1080),
            &Bloom::default(),
            BloomResolution::Half,
        );
        assert_eq!(shape.count, Bloom::DEFAULT_LEVELS);
        assert_eq!(shape.level_size(0), UVec2::new(960, 540));
        assert_eq!(shape.level_size(1), UVec2::new(480, 270));
        assert_eq!(shape.level_size(5), UVec2::new(30, 16));
    }

    #[test]
    fn the_coarsest_level_is_the_same_share_of_the_screen_at_every_resolution() {
        let coarsest = |width, height| {
            let shape = ChainShape::new(
                UVec2::new(width, height),
                &Bloom::default(),
                BloomResolution::Half,
            );
            shape.level_size(shape.count - 1).as_vec2() / Vec2::new(width as f32, height as f32)
        };
        let full_hd = coarsest(1920, 1080);
        assert!((coarsest(3840, 2160) - full_hd).abs().max_element() < 1e-3);
        assert!((coarsest(2560, 1440) - full_hd).abs().max_element() < 1e-3);
    }

    #[test]
    fn a_quarter_resolution_starts_one_level_further_and_reaches_as_far() {
        let size = UVec2::new(1920, 1080);
        let half = ChainShape::new(size, &Bloom::default(), BloomResolution::Half);
        let quarter = ChainShape::new(size, &Bloom::default(), BloomResolution::Quarter);
        assert_eq!(quarter.level_size(0), UVec2::new(480, 270));
        assert_eq!(quarter.count, half.count - 1);
        assert_eq!(
            quarter.level_size(quarter.count - 1),
            half.level_size(half.count - 1)
        );
    }

    #[test]
    fn levels_are_at_least_one_and_at_most_what_the_size_allows() {
        let shape = |levels, size| {
            ChainShape::new(
                size,
                &Bloom {
                    levels,
                    ..Bloom::default()
                },
                BloomResolution::Half,
            )
            .count
        };
        assert_eq!(shape(0, UVec2::new(1920, 1080)), 1);
        // 960 texels halve down to one in 9 steps: 10 levels.
        assert_eq!(shape(32, UVec2::new(1920, 1080)), 10);
        assert_eq!(shape(6, UVec2::new(4, 4)), 2, "2×2 texels, then one");
        assert_eq!(shape(6, UVec2::ONE), 1, "a window of one pixel");
    }
}
