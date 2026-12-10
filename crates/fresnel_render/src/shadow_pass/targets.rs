//! The shadows' images at one size, and the bind groups their passes read them through.
//!
//! The front and back of what the screen shows and the history are kept two by two: each frame writes one and reads
//! the other, the previous frame's, then the next frame the other way round.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, Buffer, CommandEncoder, Device, LoadOp, Operations, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp, TextureView,
};

use super::{
    DEPTHS, FILTERED, FOUND, GUIDE, HISTORY, ROWS, SHADOWS_ZONE, Stage, Stages, create_bind_group,
};
use crate::gbuffer::GBuffer;
use crate::gpu_timer::GpuTimer;
use crate::view_uniform::ViewUniform;

/// The passes of the shadows, timed together.
const PASSES: usize = 5;
/// Images a pass of the shadows draws into, at most.
const MAX_ATTACHMENTS: usize = 2;

/// The bind groups of a frame writing the front and back and the history of one index of the pairs.
struct Groups {
    march: BindGroup,
    temporal: BindGroup,
    rows: BindGroup,
    columns: BindGroup,
    /// What the passes after the shadows read: the settings, the smoothed visibility, the front and back.
    mask: BindGroup,
}

/// The shadows' images for a screen of one size, at one resolution.
pub(super) struct Targets {
    /// The screen's pixels.
    pub(super) screen: UVec2,
    /// Screen pixels along each side of a pixel of the shadows.
    pub(super) scale: u32,
    /// The front and the back of what the screen shows, this frame's and the previous one's.
    depths: [TextureView; 2],
    guide: TextureView,
    found: TextureView,
    histories: [TextureView; 2],
    rows: TextureView,
    filtered: TextureView,
    /// Reads the settings alone: the first pass reads only the G-buffer.
    depth_group: BindGroup,
    /// `groups[i]` writes `depths[i]` and `histories[i]`, reading the other ones as the previous frame's.
    groups: [Groups; 2],
    /// The index of the pairs the next frame writes.
    written: usize,
    /// Whether the history holds a frame: not before the first frame at this size.
    pub(super) has_history: bool,
}

impl Targets {
    /// The images for a screen of `screen` pixels, at `scale` screen pixels per side of a pixel of the shadows,
    /// read by `stages` with `settings`; the history empty.
    pub(super) fn new(
        device: &Device,
        stages: &Stages,
        settings: &Buffer,
        screen: UVec2,
        scale: u32,
    ) -> Self {
        let screen_size = screen.max(UVec2::ONE);
        let size = UVec2::new(screen_size.x.div_ceil(scale), screen_size.y.div_ceil(scale));
        let depths = [DEPTHS.create(device, size), DEPTHS.create(device, size)];
        let guide = GUIDE.create(device, size);
        let found = FOUND.create(device, size);
        let histories = [HISTORY.create(device, size), HISTORY.create(device, size)];
        let rows = ROWS.create(device, size);
        let filtered = FILTERED.create(device, size);
        let groups = [0, 1].map(|written| {
            let read = 1 - written;
            let bind =
                |stage: &Stage, textures: &[&TextureView]| stage.bind(device, settings, textures);
            Groups {
                march: bind(&stages.march, &[&depths[written], &guide]),
                temporal: bind(
                    &stages.temporal,
                    &[
                        &found,
                        &histories[read],
                        &depths[written],
                        &depths[read],
                        &guide,
                    ],
                ),
                rows: bind(
                    &stages.rows,
                    &[&histories[written], &depths[written], &guide],
                ),
                columns: bind(&stages.columns, &[&rows, &depths[written], &guide]),
                mask: create_bind_group(
                    device,
                    &stages.mask,
                    settings,
                    &[&filtered, &depths[written]],
                ),
            }
        });
        Self {
            screen,
            scale,
            depth_group: stages.depth.bind(device, settings, &[]),
            depths,
            guide,
            found,
            histories,
            rows,
            filtered,
            groups,
            written: 0,
            has_history: false,
        }
    }

    /// What the passes after the shadows read of the frame last recorded.
    pub(super) fn mask_group(&self) -> &BindGroup {
        &self.groups[1 - self.written].mask
    }

    /// Records into `encoder` the passes of `stages`, reading `view` and `gbuffer`, timed together by `timer`;
    /// returns their draw calls.
    pub(super) fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        stages: &Stages,
        view: &ViewUniform,
        gbuffer: &GBuffer,
    ) -> u32 {
        let written = self.written;
        let groups = &self.groups[written];
        let passes: [(&Stage, &BindGroup, &[&TextureView]); PASSES] = [
            (
                &stages.depth,
                &self.depth_group,
                &[&self.depths[written], &self.guide],
            ),
            (&stages.march, &groups.march, &[&self.found]),
            (
                &stages.temporal,
                &groups.temporal,
                &[&self.histories[written]],
            ),
            (&stages.rows, &groups.rows, &[&self.rows]),
            (&stages.columns, &groups.columns, &[&self.filtered]),
        ];
        for (index, (stage, group, targets)) in passes.into_iter().enumerate() {
            let mut attachments: [Option<RenderPassColorAttachment>; MAX_ATTACHMENTS] =
                [None, None];
            for (attachment, view) in attachments.iter_mut().zip(targets) {
                *attachment = Some(RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(wgpu::Color::BLACK),
                        store: StoreOp::Store,
                    },
                });
            }
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some(SHADOWS_ZONE),
                color_attachments: &attachments[..targets.len()],
                timestamp_writes: timer.span_pass(SHADOWS_ZONE, index, PASSES),
                ..RenderPassDescriptor::default()
            });
            stage.draw(&mut pass, view, gbuffer, group);
        }
        self.written = 1 - written;
        self.has_history = true;
        PASSES as u32
    }
}
