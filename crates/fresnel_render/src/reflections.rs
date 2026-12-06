//! The screen-space reflections of the smooth opaque pixels, as in Unreal and Unity: from each
//! pixel, a ray reflected by its normal steps through the depth buffer, and the pixel reflects
//! the lit image where the ray meets a surface (`reflections.wgsl`).
//!
//! The lighting pass draws the opaque pixels into the lit image, a texture with mip levels, each
//! half the size of the one before, instead of the HDR target. The mip levels are made from it,
//! then the reflection pass draws every pixel into the HDR target: the lit image, where the light
//! of the ambient light from the mirror direction of each smooth pixel is replaced by what its
//! ray meets, read from the mip level its roughness blurs it to, and weighed by the PBR model as
//! the ambient light is. Where the ray leaves the screen, goes too far, turns towards the camera
//! or meets nothing, the pixel fades back to the ambient light.
//!
//! The rays read the lit image of the current frame: what moves is reflected where it is, without
//! the motion vectors that the image of the frame before would need. The semi-transparent pixels
//! and the particles, drawn after it, are not reflected, nor the reflections themselves.
//!
//! A frame whose opaque sprites have no ORM map has no smooth pixel: the lighting pass then draws
//! straight into the HDR target, and the reflections cost nothing. The lit image is created the
//! first time a frame needs it.

use std::num::NonZero;

use bytemuck::{Pod, Zeroable};
use fresnel_math::glam::Mat3;

use crate::bloom::fullscreen_pipeline;
use crate::hdr::{HDR_FORMAT, TRIANGLE_VERTICES};
use crate::lighting::ambient_layout_entry;
use crate::view::size_to_vec2;

/// The source of the shader of the reflections, after the vertex shaders that cover the target,
/// the mapping of the depths, which it reads back, and the PBR model, which weighs the
/// reflections.
pub(crate) const REFLECTION_SHADER: &str = concat!(
    include_str!("fullscreen.wgsl"),
    include_str!("depth.wgsl"),
    include_str!("pbr.wgsl"),
    include_str!("reflections.wgsl"),
);

/// The label of the reflection pass and of its pipeline.
const LABEL: &str = "reflections";
/// The label of the passes that make the mip levels of the lit image, and of their pipeline.
const MIP_LABEL: &str = "reflection mips";

/// The binding of the uniform of the frame, in the bind group of the reflection pass.
const UNIFORM_BINDING: u32 = 5;
/// The binding of the lit image, in the bind groups of the reflection pass and of the mip levels.
const IMAGE_BINDING: u32 = 6;
/// The binding of the sampler of the lit image, in the same bind groups.
const SAMPLER_BINDING: u32 = 7;

/// The most mip levels of the lit image: down to a 32nd of the target, enough for the blur of the
/// roughest pixels that reflect what their ray meets.
const MAX_LEVELS: u32 = 6;

/// The frame as the reflection pass reads it from its uniform buffer: `Reflection` in
/// `reflections.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct ReflectionUniform {
    /// The columns of the matrix that turns a direction of the space of the camera, in tiles,
    /// into the pixels across and down the target and the depth, in tiles, it moves by, each
    /// followed by `0.0`.
    to_pixel: [[f32; 4]; 3],
    /// The size of the target, in pixels.
    size: [f32; 2],
    /// The last mip level of the lit image.
    last_level: f32,
    /// Pads the structure to the size WGSL gives it, a multiple of the alignment of a matrix.
    padding: u32,
}

/// What the reflection pass reads that other passes own: the uniform buffer of the ambient
/// light, the buffers of the lighting and the depth buffer.
pub(crate) struct ReflectionInputs<'a> {
    pub(crate) ambient: &'a wgpu::Buffer,
    /// The buffers of the lighting, in the order of the targets of the opaque pass.
    pub(crate) buffers: [&'a wgpu::TextureView; 3],
    pub(crate) depth: &'a wgpu::TextureView,
}

/// The reflections of the smooth opaque pixels.
pub(crate) struct ReflectionPass {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    mip_layout: wgpu::BindGroupLayout,
    mip_pipeline: wgpu::RenderPipeline,
    /// Linear between the texels and between the mip levels, clamped to the edges.
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    /// The lit image, once a frame has needed it, for targets of its size.
    image: Option<LitImage>,
    /// Whether the frame prepared last has smooth pixels, which are reflected.
    on: bool,
}

impl ReflectionPass {
    /// The reflections, which draw into HDR targets.
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let texture_entry = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let image_entries = [
            texture_entry(IMAGE_BINDING, true),
            wgpu::BindGroupLayoutEntry {
                binding: SAMPLER_BINDING,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ];
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[
                ambient_layout_entry(0),
                texture_entry(1, false),
                texture_entry(2, false),
                texture_entry(3, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: UNIFORM_BINDING,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZero::new(size_of::<ReflectionUniform>() as u64),
                    },
                    count: None,
                },
                image_entries[0],
                image_entries[1],
            ],
        });
        let mip_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(MIP_LABEL),
            entries: &image_entries,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(LABEL),
            source: wgpu::ShaderSource::Wgsl(REFLECTION_SHADER.into()),
        });
        let pipeline = |label, layout: &wgpu::BindGroupLayout, fragment| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            let target = wgpu::ColorTargetState {
                format: HDR_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            };
            fullscreen_pipeline(device, &pipeline_layout, &shader, fragment, target)
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some(LABEL),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        Self {
            pipeline: pipeline(LABEL, &layout, "reflect_pixels"),
            mip_pipeline: pipeline(MIP_LABEL, &mip_layout, "halve"),
            layout,
            mip_layout,
            sampler,
            uniform: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(LABEL),
                size: size_of::<ReflectionUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            image: None,
            on: false,
        }
    }

    /// Prepares the reflections of a frame of `size` pixels, if `smooth`, when it has smooth
    /// opaque pixels, seen through `to_pixel`, which turns a direction of the space of the
    /// camera into the pixels and the depth it moves by. Otherwise, the frame draws no
    /// reflection.
    ///
    /// `resized` says whether `inputs` were created again since the last frame: the lit image,
    /// bound with them, is then created again when it is next needed.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        smooth: Option<Mat3>,
        size: (u32, u32),
        inputs: &ReflectionInputs<'_>,
        resized: bool,
    ) {
        if resized {
            self.image = None;
        }
        self.on = smooth.is_some();
        let Some(to_pixel) = smooth else {
            return;
        };
        let image = self.image.get_or_insert_with(|| {
            LitImage::new(
                device,
                (&self.layout, &self.mip_layout),
                &self.sampler,
                &self.uniform,
                inputs,
                size,
            )
        });
        let columns = to_pixel.to_cols_array_2d();
        #[expect(
            clippy::cast_precision_loss,
            reason = "there are at most `MAX_LEVELS` levels, which `f32` holds exactly"
        )]
        let last_level = (image.levels.len() - 1) as f32;
        let uniform = ReflectionUniform {
            to_pixel: columns.map(|[x, y, z]| [x, y, z, 0.0]),
            size: size_to_vec2(size).to_array(),
            last_level,
            padding: 0,
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
    }

    /// The lit image the lighting pass draws into, instead of the HDR target, when the frame
    /// prepared last has reflections.
    pub(crate) fn lit_image(&self) -> Option<&wgpu::TextureView> {
        self.image
            .as_ref()
            .filter(|_| self.on)
            .map(|image| &image.levels[0].view)
    }

    /// Records the mip levels of the lit image, then the reflections into `target`, an HDR
    /// target, which they cover whole, if the frame prepared last has reflections.
    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let Some(image) = self.image.as_ref().filter(|_| self.on) else {
            return;
        };
        let draw = |encoder: &mut wgpu::CommandEncoder,
                    label: &str,
                    pipeline: &wgpu::RenderPipeline,
                    bind_group: &wgpu::BindGroup,
                    target: &wgpu::TextureView| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    // Every pixel is written: what the target held is not read.
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..wgpu::RenderPassDescriptor::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..TRIANGLE_VERTICES, 0..1);
        };
        for pair in image.levels.windows(2) {
            let [above, level] = pair else {
                continue;
            };
            draw(
                encoder,
                MIP_LABEL,
                &self.mip_pipeline,
                &above.source,
                &level.view,
            );
        }
        draw(encoder, LABEL, &self.pipeline, &image.bind_group, target);
    }

    /// How many mip levels the lit image has, if it exists.
    #[cfg(test)]
    pub(crate) fn levels(&self) -> usize {
        self.image.as_ref().map_or(0, |image| image.levels.len())
    }
}

/// The lit image of the opaque pixels, with its mip levels, for targets of one size.
struct LitImage {
    /// Each mip level, the largest first.
    levels: Vec<MipLevel>,
    /// The bind group of the reflection pass, which reads every level.
    bind_group: wgpu::BindGroup,
}

/// A mip level of the lit image.
struct MipLevel {
    /// The view the level is drawn into.
    view: wgpu::TextureView,
    /// The bind group that reads it, to make the level after it.
    source: wgpu::BindGroup,
}

impl LitImage {
    /// The lit image of targets of `(width, height)` pixels, bound in the bind groups of
    /// `layouts`, of the reflection pass and of the mip levels, with `sampler`, `uniform` and
    /// `inputs`.
    fn new(
        device: &wgpu::Device,
        (layout, mip_layout): (&wgpu::BindGroupLayout, &wgpu::BindGroupLayout),
        sampler: &wgpu::Sampler,
        uniform: &wgpu::Buffer,
        inputs: &ReflectionInputs<'_>,
        (width, height): (u32, u32),
    ) -> Self {
        let level_count = levels((width, height));
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lit image"),
            size: wgpu::Extent3d {
                width,
                height,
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
        let levels = (0..level_count)
            .map(|level| {
                let view = texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("lit image level"),
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..wgpu::TextureViewDescriptor::default()
                });
                let source = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(MIP_LABEL),
                    layout: mip_layout,
                    entries: &image_entries(&view, sampler),
                });
                MipLevel { view, source }
            })
            .collect();
        let every_level = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let texture = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        let [albedo, normal, orm] = inputs.buffers;
        let [image, image_sampler] = image_entries(&every_level, sampler);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(LABEL),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: inputs.ambient.as_entire_binding(),
                },
                texture(1, albedo),
                texture(2, normal),
                texture(3, orm),
                texture(4, inputs.depth),
                wgpu::BindGroupEntry {
                    binding: UNIFORM_BINDING,
                    resource: uniform.as_entire_binding(),
                },
                image,
                image_sampler,
            ],
        });
        Self { levels, bind_group }
    }
}

/// The entries of a bind group that read `view` of the lit image through `sampler`.
fn image_entries<'a>(
    view: &'a wgpu::TextureView,
    sampler: &'a wgpu::Sampler,
) -> [wgpu::BindGroupEntry<'a>; 2] {
    [
        wgpu::BindGroupEntry {
            binding: IMAGE_BINDING,
            resource: wgpu::BindingResource::TextureView(view),
        },
        wgpu::BindGroupEntry {
            binding: SAMPLER_BINDING,
            resource: wgpu::BindingResource::Sampler(sampler),
        },
    ]
}

/// How many mip levels the lit image of a target of `(width, height)` pixels has: down to a
/// texel, or [`MAX_LEVELS`].
fn levels((width, height): (u32, u32)) -> u32 {
    (width.max(height).max(1).ilog2() + 1).min(MAX_LEVELS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_is_valid_wgsl() {
        crate::test_support::assert_valid_wgsl(REFLECTION_SHADER);
    }

    #[test]
    fn the_lit_image_goes_down_a_few_levels() {
        assert_eq!(levels((1920, 1080)), MAX_LEVELS);
        assert_eq!(levels((64, 32)), MAX_LEVELS);
        assert_eq!(levels((16, 8)), 5);
        assert_eq!(levels((1, 1)), 1);
    }

    #[test]
    fn the_uniform_has_the_size_wgsl_gives_it() {
        // A `mat3x3<f32>` of 48 bytes, a `vec2<f32>` and an `f32`, rounded up to 16 bytes.
        assert_eq!(size_of::<ReflectionUniform>(), 64);
    }
}
