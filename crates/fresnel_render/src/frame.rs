//! The passes of a frame, in their order: the sprites into the HDR target, its bloom and its
//! tonemapping to the output, with the other post-processing effects, then the lines over it.

use fresnel_assets::Assets;
use fresnel_ecs::World;

use crate::hdr::TonemapPass;
use crate::lines::LinePass;
use crate::pass::SpritePass;
use crate::volume::VolumeBlend;
use crate::{Line, RenderConfig};

/// Draws a frame into an output, such as the surface of the window.
///
/// The sprites are drawn in HDR, then tonemapped to the output, with the post-processing effects
/// of the volumes of the world. The lines are drawn after the tonemapping, straight into the
/// output: they keep their own colours.
pub(crate) struct FramePasses {
    volumes: VolumeBlend,
    sprites: SpritePass,
    tonemap: TonemapPass,
    lines: LinePass,
}

impl FramePasses {
    /// The passes of the art set up by `config`, drawing into outputs of `output_format`, which
    /// should be an sRGB format.
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        output_format: wgpu::TextureFormat,
        config: RenderConfig,
    ) -> Self {
        let sprites = SpritePass::new(device, queue, config);
        let tonemap = TonemapPass::new(device, output_format);
        let lines = LinePass::new(
            device,
            output_format,
            config.projection,
            sprites.view_layout(),
        );
        Self {
            volumes: VolumeBlend::new(&config),
            sprites,
            tonemap,
            lines,
        }
    }

    /// Forgets the textures of the images and of the depth maps that the last update of `assets`
    /// reloaded (see [`SpritePass::forget_reloaded`]).
    pub(crate) fn forget_reloaded(&mut self, assets: &Assets) {
        self.sprites.forget_reloaded(assets);
    }

    /// Prepares the sprites of `world`, its post-processing and `lines` for an output of
    /// `output_size` pixels.
    ///
    /// The settings of the post-processing are those of the volumes of `world` blended at its
    /// camera: a world without volumes is drawn without post-processing.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &mut World,
        assets: &Assets,
        lines: &[Line],
        output_size: (u32, u32),
    ) {
        self.tonemap.fit(device, output_size);
        let post = self.volumes.blend(world);
        self.tonemap.prepare(device, queue, &post);
        self.sprites
            .prepare(device, queue, world, assets, output_size);
        self.lines.prepare(device, queue, lines);
    }

    /// Records the frame prepared by [`prepare`](Self::prepare) into `output`.
    pub(crate) fn encode(&self, encoder: &mut wgpu::CommandEncoder, output: &wgpu::TextureView) {
        self.sprites.encode(encoder, self.tonemap.source());
        self.tonemap.encode(encoder, output);
        if let Some(view) = self.sprites.view() {
            self.lines.encode(encoder, output, view);
        }
    }
}
