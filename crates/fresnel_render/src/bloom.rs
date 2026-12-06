//! The bloom: the light of the brightest pixels of the HDR image, blurred at several sizes and
//! added back to it by the tonemapping.
//!
//! The method is the one of Call of Duty: Advanced Warfare (Jimenez, 2014), which Unity and
//! Unreal use too. The image is filtered down a chain of textures, each half the size of the one
//! before: the first step keeps the part of each pixel above the threshold, weighed by the Karis
//! average so that a lone very bright pixel does not flicker, and each step takes 13 samples of
//! the texture above. The chain is then filtered back up by a 3×3 tent, each step mixed into the
//! texture above it by the scatter: the first texture, half the size of the screen, ends up
//! holding the light blurred at every size of the chain, which the tonemapping adds to the image.
//!
//! The chain is created the first time the bloom is turned on: while it is off, nothing is drawn
//! and no texture is created.

use crate::hdr::{HDR_FORMAT, TRIANGLE_VERTICES};

/// The source of the shader of the bloom, after the settings and the vertex shaders that cover
/// the target.
pub(crate) const BLOOM_SHADER: &str = concat!(
    include_str!("post.wgsl"),
    include_str!("fullscreen.wgsl"),
    include_str!("bloom.wgsl"),
);

/// The label of the passes of the bloom and of their pipelines.
const LABEL: &str = "bloom";

/// The most textures the chain holds: more than a screen needs, whose larger side would have to
/// be above 262,144 pixels to reach it.
const MAX_LEVELS: u32 = 16;

/// The bloom of the HDR target.
pub(crate) struct BloomPass {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    prefilter: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    /// The chain of textures, once the bloom has been turned on.
    chain: Option<Chain>,
}

impl BloomPass {
    /// The bloom, which filters the textures with `sampler`, linear and clamped to the edges.
    pub(crate) fn new(device: &wgpu::Device, sampler: wgpu::Sampler) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[
                post_layout_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(LABEL),
            source: wgpu::ShaderSource::Wgsl(BLOOM_SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(LABEL),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry_point: &str, blend: Option<wgpu::BlendState>| {
            fullscreen_pipeline(
                device,
                &pipeline_layout,
                &shader,
                entry_point,
                wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                },
            )
        };
        // A step up mixes the light of the smaller texture into the target by the scatter, the
        // constant of the blending: `source × scatter + target × (1 - scatter)`.
        let mix = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::OneMinusConstant,
            operation: wgpu::BlendOperation::Add,
        };
        Self {
            prefilter: pipeline("prefilter", None),
            down: pipeline("down", None),
            up: pipeline(
                "up",
                Some(wgpu::BlendState {
                    color: mix,
                    alpha: mix,
                }),
            ),
            layout,
            sampler,
            chain: None,
        }
    }

    /// Creates the chain again if it does not exist yet, or does not fit `scene`, the HDR target
    /// of `size` pixels, and `post`, the uniform buffer of the settings. Returns whether it did,
    /// so that the tonemapping binds its new first texture.
    pub(crate) fn fit(
        &mut self,
        device: &wgpu::Device,
        scene: &wgpu::TextureView,
        post: &wgpu::Buffer,
        size: (u32, u32),
    ) -> bool {
        if self.chain.as_ref().is_some_and(|chain| chain.size == size) {
            return false;
        }
        self.chain = Some(Chain::new(
            device,
            &self.layout,
            &self.sampler,
            scene,
            post,
            size,
        ));
        true
    }

    /// Forgets the chain, made for an HDR target that is no longer drawn into, and frees its
    /// textures.
    pub(crate) fn forget(&mut self) {
        self.chain = None;
    }

    /// The first texture of the chain, which holds the bloom once it is drawn, if the chain
    /// exists.
    pub(crate) fn result(&self) -> Option<&wgpu::TextureView> {
        self.chain.as_ref().map(|chain| &chain.views[0])
    }

    /// The textures of the chain, half the size of the screen, then each half the size of the one
    /// before, if the chain exists.
    #[cfg(test)]
    pub(crate) fn levels(&self) -> usize {
        self.chain.as_ref().map_or(0, |chain| chain.views.len())
    }

    /// Records the bloom of the HDR target into the chain, mixing each step up by `scatter`,
    /// from `0.0` to `1.0`. Draws nothing if the chain does not exist.
    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder, scatter: f64) {
        let Some(chain) = &self.chain else {
            return;
        };
        let step = |encoder: &mut wgpu::CommandEncoder,
                    pipeline: &wgpu::RenderPipeline,
                    source: &wgpu::BindGroup,
                    target: &wgpu::TextureView,
                    load: wgpu::LoadOp<wgpu::Color>| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(LABEL),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..wgpu::RenderPassDescriptor::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, source, &[]);
            pass.set_blend_constant(wgpu::Color {
                r: scatter,
                g: scatter,
                b: scatter,
                a: scatter,
            });
            pass.draw(0..TRIANGLE_VERTICES, 0..1);
        };
        // Every pixel of a step down is written: what the target held is not read.
        let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        step(
            encoder,
            &self.prefilter,
            &chain.scene,
            &chain.views[0],
            clear,
        );
        for level in 1..chain.views.len() {
            step(
                encoder,
                &self.down,
                &chain.levels[level - 1],
                &chain.views[level],
                clear,
            );
        }
        for level in (1..chain.views.len()).rev() {
            step(
                encoder,
                &self.up,
                &chain.levels[level],
                &chain.views[level - 1],
                wgpu::LoadOp::Load,
            );
        }
    }
}

/// The chain of textures of the bloom, for a screen of one size.
struct Chain {
    /// The size of the screen, in pixels.
    size: (u32, u32),
    /// A view of each texture of the chain, the largest first.
    views: Vec<wgpu::TextureView>,
    /// The bind group that reads the HDR target.
    scene: wgpu::BindGroup,
    /// The bind group that reads each texture of the chain.
    levels: Vec<wgpu::BindGroup>,
}

impl Chain {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        scene: &wgpu::TextureView,
        post: &wgpu::Buffer,
        (width, height): (u32, u32),
    ) -> Self {
        let first = ((width / 2).max(1), (height / 2).max(1));
        let level_count = levels(first);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(LABEL),
            size: wgpu::Extent3d {
                width: first.0,
                height: first.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: level_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let views: Vec<_> = (0..level_count)
            .map(|level| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some(LABEL),
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..wgpu::TextureViewDescriptor::default()
                })
            })
            .collect();
        let bind_group = |source: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(LABEL),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: post.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        Self {
            size: (width, height),
            scene: bind_group(scene),
            levels: views.iter().map(bind_group).collect(),
            views,
        }
    }
}

/// How many textures the chain holds when its first one is `(width, height)` pixels: down to
/// 4 to 8 pixels along its larger side, as in Unity, so that the light spreads over the same
/// part of the screen whatever its size.
fn levels((width, height): (u32, u32)) -> u32 {
    width
        .max(height)
        .ilog2()
        .saturating_sub(1)
        .clamp(1, MAX_LEVELS)
}

/// The entry of a bind group layout, at `binding`, of the uniform buffer of the settings of the
/// post-processing.
pub(crate) fn post_layout_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// A pipeline that covers its target with one triangle of `vertex_uv` (`fullscreen.wgsl`), and
/// colours it with the fragment shader `entry_point` of `shader`.
pub(crate) fn fullscreen_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    entry_point: &str,
    target: wgpu::ColorTargetState,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry_point),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex_uv"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry_point),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(target)],
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chain_goes_down_to_a_few_pixels() {
        // 960×540 for a 1920×1080 screen: down to 7×4.
        assert_eq!(levels((960, 540)), 8);
        assert_eq!(levels((640, 400)), 8);
        assert_eq!(levels((1920, 1080)), 9);
        assert_eq!(levels((1, 1)), 1);
        assert_eq!(levels((4, 2)), 1);
        assert_eq!(levels((u32::MAX, 1)), MAX_LEVELS);
    }

    #[test]
    fn shader_is_valid_wgsl() {
        crate::test_support::assert_valid_wgsl(BLOOM_SHADER);
    }
}
