//! Smooths sprites' edges after tonemapping, as [`AntiAliasing`] says: the output draws the frame's image,
//! sRGB-encoded, into an image of its own, which FXAA or SMAA smooths into the surface, dithered. Off, or with the
//! temporal anti-aliasing (`taa_pass.rs`, before tonemapping), the output draws into the surface and nothing here
//! runs.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, CommandEncoder, Device, FilterMode, Queue, RenderPass, Sampler, TextureFormat,
    TextureView,
};

use crate::anti_aliasing::AntiAliasing;
use crate::film_grain::FilmGrain;
use crate::fxaa_pass::FxaaPass;
use crate::gpu_textures::create_sampler;
use crate::gpu_timer::GpuTimer;
use crate::render_target::RenderTarget;
use crate::smaa_pass::{SMAA_PASS_COUNT, SmaaPass, SmaaTargets};

/// The passes smoothing the edges, timed together. Also their name in the GPU timings.
pub(crate) const ANTI_ALIASING_PASS: &str = "render.anti_aliasing";

/// The frame's image as the edge anti-aliasing reads it: tonemapped and sRGB-encoded, so that contrasts and blends
/// follow what the eye sees, in 10 bits a channel, four times finer than the surface's, so that the dithering
/// after it still breaks gradients' bands.
pub(crate) const ENCODED_IMAGE: RenderTarget = RenderTarget {
    label: "render.anti_aliasing.image",
    format: TextureFormat::Rgb10a2Unorm,
};

/// Where the shaders of FXAA and SMAA bind the image (`shaders/fxaa.wgsl`, `shaders/smaa.wgsl`), after the sampler.
pub(crate) const IMAGE_BINDING: u32 = 1;
/// Where the pass drawing into the surface, FXAA's or SMAA's last, binds the film grain (`FILM_GRAIN_GROUP` in
/// their shaders), after the image's group.
pub(crate) const FILM_GRAIN_GROUP: u32 = 1;

/// The pipelines of each method, the sampler they read through, and the textures of the method in use.
pub(crate) struct AntiAliasingPass {
    fxaa: FxaaPass,
    smaa: SmaaPass,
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
}

impl AntiAliasingPass {
    /// The passes drawing into the surface, of `format`, with the `film_grain`; nothing is smoothed until
    /// [`prepare`](Self::prepare) says to.
    pub(crate) fn new(
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        film_grain: &FilmGrain,
    ) -> Self {
        Self {
            fxaa: FxaaPass::new(device, format, film_grain),
            smaa: SmaaPass::new(device, queue, format, film_grain),
            sampler: create_sampler(device, FilterMode::Linear),
            targets: None,
        }
    }

    /// Smooths the edges of the next frames, `size` pixels, as `anti_aliasing` says: makes the image and the
    /// method's textures again when the method or the size changes; frees them when the edges are not smoothed
    /// after tonemapping (off, or the temporal anti-aliasing).
    pub(crate) fn prepare(&mut self, device: &Device, anti_aliasing: AntiAliasing, size: UVec2) {
        if !anti_aliasing.smooths_edges_after_tonemapping() {
            self.targets = None;
            return;
        }
        let is_current = self
            .targets
            .as_ref()
            .is_some_and(|targets| targets.anti_aliasing == anti_aliasing && targets.size == size);
        if is_current {
            return;
        }
        let image = ENCODED_IMAGE.create(device, size);
        let method = if anti_aliasing == AntiAliasing::Fxaa {
            MethodTargets::Fxaa(self.fxaa.bind(device, &image, &self.sampler))
        } else {
            MethodTargets::Smaa(self.smaa.bind(device, &image, size, &self.sampler))
        };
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

    /// Records into `encoder` the passes smoothing the image into `target`, the last adding the `film_grain`,
    /// timed together by `timer`; returns the last, for what is drawn over the image, and the draw calls made.
    /// `None` when the edges are not smoothed.
    pub(crate) fn record<'encoder>(
        &self,
        encoder: &'encoder mut CommandEncoder,
        timer: &mut GpuTimer,
        surface: (&TextureView, &FilmGrain),
    ) -> Option<(RenderPass<'encoder>, u32)> {
        Some(match &self.targets.as_ref()?.method {
            MethodTargets::Fxaa(bound) => (self.fxaa.record(encoder, timer, surface, bound), 1),
            MethodTargets::Smaa(targets) => (
                self.smaa.record(encoder, timer, surface, targets),
                SMAA_PASS_COUNT,
            ),
        })
    }
}
