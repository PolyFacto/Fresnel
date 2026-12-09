//! Smooths sprites' edges after tonemapping, as [`AntiAliasing`] says: the output draws the frame's image,
//! sRGB-encoded, into an image of its own, which FXAA, SMAA or the coverage the G-buffer records smooths into the
//! surface, dithered. Off, the output draws into the surface and nothing here runs.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, CommandEncoder, Device, FilterMode, Queue, RenderPass, Sampler, TextureFormat,
    TextureView,
};

use crate::anti_aliasing::AntiAliasing;
use crate::gbuffer::GBuffer;
use crate::gpu_textures::create_sampler;
use crate::gpu_timer::GpuTimer;
use crate::render_target::RenderTarget;
use crate::smaa_pass::{SMAA_PASS_COUNT, SmaaPass, SmaaTargets};
use crate::smoothing_pass::{COVERAGE_SHADER, FXAA_SHADER, SmoothingPass};

/// The passes smoothing the edges, timed together. Also their name in the GPU timings.
pub(crate) const ANTI_ALIASING_PASS: &str = "render.anti_aliasing";

/// The frame's image as the edge anti-aliasing reads it: tonemapped and sRGB-encoded, so that contrasts and blends
/// follow what the eye sees, in 10 bits a channel, four times finer than the surface's, so that the dithering
/// after it still breaks gradients' bands.
pub(crate) const ENCODED_IMAGE: RenderTarget = RenderTarget {
    label: "render.anti_aliasing.image",
    format: TextureFormat::Rgb10a2Unorm,
};

/// Where the shaders bind the image (`shaders/fxaa.wgsl`, `shaders/smaa.wgsl`, `shaders/coverage.wgsl`), after the
/// sampler.
pub(crate) const IMAGE_BINDING: u32 = 1;

/// The pipelines of each method, the sampler they read through, and the textures of the method in use.
pub(crate) struct AntiAliasingPass {
    fxaa: SmoothingPass,
    smaa: SmaaPass,
    coverage: SmoothingPass,
    /// Blends the four nearest texels, stretches the edges.
    sampler: Sampler,
    /// The image and the method's textures, at the screen's size; `None` while the edges are not smoothed.
    targets: Option<Targets>,
}

/// The textures of a method at a size.
struct Targets {
    anti_aliasing: AntiAliasing,
    size: UVec2,
    image: TextureView,
    method: MethodTargets,
}

/// What a method reads the image with.
enum MethodTargets {
    Fxaa(BindGroup),
    Smaa(SmaaTargets),
    Coverage(BindGroup),
}

impl AntiAliasingPass {
    /// The passes drawing into the surface, of `format`, reading `gbuffer` for the coverage; nothing is smoothed
    /// until [`prepare`](Self::prepare) says to.
    pub(crate) fn new(
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        gbuffer: &GBuffer,
    ) -> Self {
        Self {
            fxaa: SmoothingPass::new(device, format, FXAA_SHADER, None),
            smaa: SmaaPass::new(device, queue, format),
            coverage: SmoothingPass::new(device, format, COVERAGE_SHADER, Some(gbuffer)),
            sampler: create_sampler(device, FilterMode::Linear),
            targets: None,
        }
    }

    /// Smooths the edges of the next frames, `size` pixels, as `anti_aliasing` says: makes the image and the
    /// method's textures again when the method or the size changes; frees them when the edges are not smoothed.
    pub(crate) fn prepare(&mut self, device: &Device, anti_aliasing: AntiAliasing, size: UVec2) {
        let bind: fn(&Self, &Device, &TextureView, UVec2) -> MethodTargets = match anti_aliasing {
            AntiAliasing::Off => {
                self.targets = None;
                return;
            }
            AntiAliasing::Fxaa => |pass, device, image, _| {
                MethodTargets::Fxaa(pass.fxaa.bind(device, image, &pass.sampler))
            },
            AntiAliasing::Smaa => |pass, device, image, size| {
                MethodTargets::Smaa(pass.smaa.bind(device, image, size, &pass.sampler))
            },
            AntiAliasing::Coverage => |pass, device, image, _| {
                MethodTargets::Coverage(pass.coverage.bind(device, image, &pass.sampler))
            },
        };
        let is_current = self
            .targets
            .as_ref()
            .is_some_and(|targets| targets.anti_aliasing == anti_aliasing && targets.size == size);
        if is_current {
            return;
        }
        let image = ENCODED_IMAGE.create(device, size);
        let method = bind(self, device, &image, size);
        self.targets = Some(Targets {
            anti_aliasing,
            size,
            image,
            method,
        });
    }

    /// The image the output draws the frame into, for the edges to be smoothed; `None` when they are not: the
    /// output draws into the surface.
    pub(crate) fn image(&self) -> Option<&TextureView> {
        self.targets.as_ref().map(|targets| &targets.image)
    }

    /// Records into `encoder` the passes smoothing the image into `target`, reading `gbuffer` for the coverage,
    /// timed together by `timer`; returns the last, for what is drawn over the image, and the draw calls made.
    /// `None` when the edges are not smoothed.
    pub(crate) fn record<'encoder>(
        &self,
        encoder: &'encoder mut CommandEncoder,
        timer: &mut GpuTimer,
        target: &TextureView,
        gbuffer: &GBuffer,
    ) -> Option<(RenderPass<'encoder>, u32)> {
        Some(match &self.targets.as_ref()?.method {
            MethodTargets::Fxaa(bound) => {
                (self.fxaa.record(encoder, timer, target, bound, gbuffer), 1)
            }
            MethodTargets::Coverage(bound) => (
                self.coverage.record(encoder, timer, target, bound, gbuffer),
                1,
            ),
            MethodTargets::Smaa(targets) => (
                self.smaa.record(encoder, timer, target, targets),
                SMAA_PASS_COUNT,
            ),
        })
    }
}
