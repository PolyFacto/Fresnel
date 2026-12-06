//! The HDR target the sprites are drawn into, and the tonemapping that brings it back to the
//! range of the screen, with the post-processing effects around it.
//!
//! The target holds linear colours in half floats, which keep the values above `1.0` that the
//! lights add up to. The tonemapping is the Khronos PBR Neutral tonemapper, made to show the
//! colours of the textures as they are: its toe removes the `0.04` of reflection that the PBR
//! lighting adds to every surface, the colours whose brightest channel is then below `0.76` are
//! kept, and the brighter ones are compressed towards `1.0`, keeping their hue. A pixel beyond
//! the largest half float, infinite in the target, is shown as the largest half float is, the
//! brightest colour, instead of the black its values that are not numbers would give.
//!
//! The same pass applies the effects of the [`PostProcess`] of the frame that are turned on: the
//! exposure, the bloom drawn before it (`bloom.rs`) and the colour grading before the tonemapping,
//! the vignette after it. Each one is skipped by a branch on its flag, the same for every pixel.

use wgpu::util::DeviceExt;

use crate::PostProcess;
use crate::bloom::{BloomPass, fullscreen_pipeline, post_layout_entry};
use crate::post::{PostUniform, flags};

/// The format of the HDR target: linear colours in half floats, which every GPU draws, blends
/// and samples.
pub(crate) const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The reflection the toe of the tonemapping removes from the colours, `TOE_OFFSET` in
/// `tonemap.wgsl`: the 4% the PBR lighting adds to every surface that is not metallic.
const TOE_OFFSET: f64 = 0.04;

/// The vertices of the triangle that covers the whole output (see `fullscreen.wgsl`).
pub(crate) const TRIANGLE_VERTICES: u32 = 3;
/// The label of the pass of the tonemapping and of its pipeline.
const LABEL: &str = "tonemap";

/// The source of the shader of the tonemapping, after the settings of the post-processing and the
/// vertex shaders that cover the output.
pub(crate) const TONEMAP_SHADER: &str = concat!(
    include_str!("post.wgsl"),
    include_str!("fullscreen.wgsl"),
    include_str!("tonemap.wgsl")
);

/// Tonemaps the HDR target, which the passes before it draw into, to the output, with the
/// post-processing effects of the frame.
pub(crate) struct TonemapPass {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    /// The uniform buffer of the settings of the post-processing, which the bloom reads too.
    post: wgpu::Buffer,
    /// The settings of the frame, as written into `post`.
    uniform: PostUniform,
    /// The scatter of the bloom of the frame.
    scatter: f64,
    bloom: BloomPass,
    /// A texture of one black pixel, bound in place of the bloom until it is first turned on.
    no_bloom: wgpu::TextureView,
    source: HdrTarget,
    /// The bind group of the HDR target, the settings and the bloom.
    bind_group: wgpu::BindGroup,
}

impl TonemapPass {
    /// The tonemapping into outputs of `output_format`, which should be an sRGB format, with
    /// every effect turned off.
    pub(crate) fn new(device: &wgpu::Device, output_format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        // Read one texel per pixel, without filtering.
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                post_layout_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(LABEL),
            source: wgpu::ShaderSource::Wgsl(TONEMAP_SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(LABEL),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = fullscreen_pipeline(
            device,
            &pipeline_layout,
            &shader,
            "fragment",
            wgpu::ColorTargetState {
                format: output_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            },
        );
        // Linear between the texels, clamped to the edges of the textures.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some(LABEL),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let uniform = PostUniform::new(&PostProcess::default());
        let post = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("post-processing"),
            contents: bytemuck::bytes_of(&uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        // Zeroed: black.
        let no_bloom = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("no bloom"),
                size: wgpu::Extent3d::default(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let source = HdrTarget::new(device, (1, 1));
        let bloom = BloomPass::new(device, sampler.clone());
        let bind_group = bind_group(device, &layout, &source.view, &post, &no_bloom, &sampler);
        Self {
            layout,
            pipeline,
            sampler,
            post,
            uniform,
            scatter: 0.0,
            bloom,
            no_bloom,
            source,
            bind_group,
        }
    }

    /// Creates the HDR target again if the output is no longer `size` pixels.
    pub(crate) fn fit(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if size != self.source.size {
            self.source = HdrTarget::new(device, size);
            // The chain of the bloom reads the old target: it is created again for the new one
            // the next time the bloom is on.
            self.bloom.forget();
            self.bind(device);
        }
    }

    /// Writes the settings of `post` for the next frames, and creates the textures of the bloom
    /// the first time it is turned on, or again for a new size of the HDR target.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        post: &PostProcess,
    ) {
        let uniform = PostUniform::new(post);
        if uniform != self.uniform {
            queue.write_buffer(&self.post, 0, bytemuck::bytes_of(&uniform));
            self.uniform = uniform;
        }
        self.scatter = post.bloom.scatter();
        if self.bloom_is_on()
            && self
                .bloom
                .fit(device, &self.source.view, &self.post, self.source.size)
        {
            self.bind(device);
        }
    }

    /// The HDR target, which the passes before the tonemapping draw into.
    pub(crate) fn source(&self) -> &wgpu::TextureView {
        &self.source.view
    }

    /// The bloom, for the tests.
    #[cfg(test)]
    pub(crate) fn bloom(&self) -> &BloomPass {
        &self.bloom
    }

    /// Records the bloom of the HDR target, if it is turned on, then the tonemapping of the HDR
    /// target, with the effects turned on, into `output`, which it covers whole.
    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder, output: &wgpu::TextureView) {
        self.encode_bloom(encoder);
        self.encode_tonemap(encoder, output);
    }

    /// Records the bloom of the HDR target, if it is turned on.
    pub(crate) fn encode_bloom(&self, encoder: &mut wgpu::CommandEncoder) {
        if self.bloom_is_on() {
            self.bloom.encode(encoder, self.scatter);
        }
    }

    /// Records the tonemapping of the HDR target, with the effects turned on, into `output`,
    /// which it covers whole, after the bloom.
    pub(crate) fn encode_tonemap(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(LABEL),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    // Every pixel is written: what the output held is not read.
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..wgpu::RenderPassDescriptor::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..TRIANGLE_VERTICES, 0..1);
    }

    /// Whether the bloom of the frame is turned on.
    fn bloom_is_on(&self) -> bool {
        self.uniform.flags() & flags::BLOOM != 0
    }

    /// Creates the bind group again, for a new HDR target or new textures of the bloom.
    fn bind(&mut self, device: &wgpu::Device) {
        self.bind_group = bind_group(
            device,
            &self.layout,
            &self.source.view,
            &self.post,
            self.bloom.result().unwrap_or(&self.no_bloom),
            &self.sampler,
        );
    }
}

/// The HDR colour whose toe the tonemapping removes to give `color`, a linear colour, so that a
/// colour that is not lit, such as the background, is shown as it is.
///
/// The toe removes `TOE_OFFSET` from every channel when the darkest one is at least twice it, and
/// less below, down to nothing for black: the darkest channel `x` then gives `x * x / (4 *
/// TOE_OFFSET)`, which this inverts. A colour whose brightest channel is then above `0.76` is
/// still compressed by the tonemapping.
pub(crate) fn before_toe(color: [f64; 3]) -> [f64; 3] {
    let darkest = color.into_iter().fold(f64::INFINITY, f64::min);
    let offset = if darkest >= TOE_OFFSET {
        TOE_OFFSET
    } else {
        (4.0 * TOE_OFFSET * darkest).sqrt() - darkest
    };
    color.map(|channel| channel + offset)
}

/// The bind group of the tonemapping: the HDR target `scene`, the settings `post`, the texture
/// of the `bloom` and the `sampler` it is read through.
fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    scene: &wgpu::TextureView,
    post: &wgpu::Buffer,
    bloom: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(LABEL),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(scene),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: post.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(bloom),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// The HDR target, as large as the output.
struct HdrTarget {
    /// Its size, in pixels.
    size: (u32, u32),
    view: wgpu::TextureView,
}

impl HdrTarget {
    /// An HDR target of `size` pixels.
    fn new(device: &wgpu::Device, (width, height): (u32, u32)) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hdr target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Self {
            size: (width, height),
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The toe of the tonemapping, as `tonemap.wgsl` computes it.
    fn toe(color: [f64; 3]) -> [f64; 3] {
        let darkest = color.into_iter().fold(f64::INFINITY, f64::min);
        let offset = if darkest < 2.0 * TOE_OFFSET {
            darkest - darkest * darkest / (4.0 * TOE_OFFSET)
        } else {
            TOE_OFFSET
        };
        color.map(|channel| channel - offset)
    }

    #[test]
    fn the_toe_gives_back_the_colour_it_was_added_to() {
        for color in [
            [0.0; 3],
            [0.001, 0.02, 0.5],
            [0.039, 0.04, 0.041],
            [0.04, 0.3, 0.7],
            [0.5; 3],
            [0.76, 0.0, 0.1],
        ] {
            let back = toe(before_toe(color));
            for (back, color) in back.into_iter().zip(color) {
                assert!((back - color).abs() < 1e-12, "{color:?} gave {back:?}");
            }
        }
    }

    #[test]
    fn the_shader_removes_the_same_toe() {
        let constant = format!("const TOE_OFFSET: f32 = {TOE_OFFSET};");
        assert!(TONEMAP_SHADER.contains(&constant), "{constant}");
    }

    #[test]
    fn shader_is_valid_wgsl() {
        crate::test_support::assert_valid_wgsl(super::TONEMAP_SHADER);
    }
}
