//! The shadows' images at one size, and the bind groups their passes read them through.
//!
//! The front and back of what the screen shows, the slots of each pixel and the history are kept two by two: each
//! frame writes one and reads the other, the previous frame's, then the next frame the other way round.

use fresnel_core::math::UVec2;
use wgpu::{
    BindGroup, BindingResource, Buffer, Color, CommandEncoder, Device, LoadOp, Operations,
    RenderPass, RenderPassColorAttachment, RenderPassDepthStencilAttachment, RenderPassDescriptor,
    StoreOp, TextureView,
};

use super::{
    DEPTHS, FILTERED, FOUND, FrameReads, GUIDE, HIDDEN, HIDDEN_DEPTH, HISTORY, ROWS, SHADOW_GROUP,
    SHADOWS_ZONE, SLOTS, Stage, Stages, create_bind_group,
};
use crate::gbuffer::FAR_DEPTH;
use crate::gpu_timer::GpuTimer;

/// The passes of the shadows, timed together.
const PASSES: usize = 6;
/// The index of the `depth` pass among them, then the `hidden` pass's: the others draw a triangle covering their
/// images.
const DEPTH_PASS: usize = 0;
const HIDDEN_PASS: usize = DEPTH_PASS + 1;
/// Images a pass of the shadows draws into, at most.
const MAX_ATTACHMENTS: usize = 2;
/// What the images drawn by a triangle covering them start at, never read: every pixel is drawn.
const CLEARED: Color = Color::BLACK;
/// What the hidden layer starts at: no surface hidden, its front and back the farthest.
const NOTHING_HIDDEN: Color = Color {
    r: FAR_DEPTH as f64,
    g: FAR_DEPTH as f64,
    b: 0.0,
    a: 0.0,
};

/// The bind groups of a frame writing the front and back and the history of one index of the pairs.
struct Groups {
    hidden: BindGroup,
    march: BindGroup,
    temporal: BindGroup,
    rows: BindGroup,
    columns: BindGroup,
    /// What the passes after the shadows read: the settings, the smoothed visibility, the front and back, the slots.
    mask: BindGroup,
}

/// The shadows' images for a screen of one size, at one resolution.
pub(super) struct Targets {
    /// The screen's pixels.
    pub(super) screen: UVec2,
    /// Screen pixels along each side of a pixel of the shadows.
    pub(super) scale: u32,
    /// Pixels of the shadows along each side.
    size: UVec2,
    /// The front and the back of what the screen shows, this frame's and the previous one's.
    depths: [TextureView; 2],
    /// The slots of each pixel, this frame's and the previous one's.
    slots: [TextureView; 2],
    hidden: TextureView,
    hidden_depth: TextureView,
    guide: TextureView,
    found: TextureView,
    histories: [TextureView; 2],
    rows: TextureView,
    filtered: TextureView,
    /// Reads the settings alone: the first pass reads only the G-buffer.
    depth_group: BindGroup,
    /// `groups[i]` writes `depths[i]`, `slots[i]` and `histories[i]`, reading the other ones as the previous
    /// frame's.
    groups: [Groups; 2],
    /// The index of the pairs the next frame writes.
    written: usize,
    /// Whether the history holds a frame: not before the first frame at this size.
    pub(super) has_history: bool,
}

impl Targets {
    /// The images for a screen of `screen` pixels, at `scale` screen pixels per side of a pixel of the shadows,
    /// read by `stages` with `settings`, the march counting its crowded places into `crowded`; the history empty.
    pub(super) fn new(
        device: &Device,
        stages: &Stages,
        (settings, crowded): (&Buffer, &Buffer),
        screen: UVec2,
        scale: u32,
    ) -> Self {
        let screen_size = screen.max(UVec2::ONE);
        let size = UVec2::new(screen_size.x.div_ceil(scale), screen_size.y.div_ceil(scale));
        let depths = [DEPTHS.create(device, size), DEPTHS.create(device, size)];
        let slots = [SLOTS.create(device, size), SLOTS.create(device, size)];
        let hidden = HIDDEN.create(device, size);
        let hidden_depth = HIDDEN_DEPTH.create(device, size);
        let guide = GUIDE.create(device, size);
        let found = FOUND.create(device, size);
        let histories = [HISTORY.create(device, size), HISTORY.create(device, size)];
        let rows = ROWS.create(device, size);
        let filtered = FILTERED.create(device, size);
        let groups = [0, 1].map(|written| {
            let read = 1 - written;
            let bind = |stage: &Stage, views: &[&TextureView]| {
                stage.bind(device, settings, &resources(views))
            };
            let mut march = resources(&[
                &depths[written],
                &guide,
                &hidden,
                &depths[read],
                &slots[read],
            ]);
            march.push(crowded.as_entire_binding());
            Groups {
                hidden: create_bind_group(
                    device,
                    &stages.hidden.layout,
                    settings,
                    &resources(&[&depths[written]]),
                ),
                march: stages.march.bind(device, settings, &march),
                temporal: bind(
                    &stages.temporal,
                    &[
                        &found,
                        &histories[read],
                        &depths[written],
                        &depths[read],
                        &guide,
                        &slots[written],
                        &slots[read],
                    ],
                ),
                rows: bind(
                    &stages.rows,
                    &[
                        &histories[written],
                        &depths[written],
                        &guide,
                        &slots[written],
                    ],
                ),
                columns: bind(
                    &stages.columns,
                    &[&rows, &depths[written], &guide, &slots[written]],
                ),
                mask: create_bind_group(
                    device,
                    &stages.mask,
                    settings,
                    &resources(&[&filtered, &depths[written], &slots[written]]),
                ),
            }
        });
        Self {
            screen,
            scale,
            size,
            depth_group: stages.depth.bind(device, settings, &[]),
            depths,
            slots,
            hidden,
            hidden_depth,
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

    /// Pixels of the shadows along each side.
    pub(super) fn size(&self) -> UVec2 {
        self.size
    }

    /// What the passes after the shadows read of the frame last recorded.
    pub(super) fn mask_group(&self) -> &BindGroup {
        &self.groups[1 - self.written].mask
    }

    /// Records into `encoder` the passes of the shadows, reading `reads`, timed together by `timer`; returns their
    /// draw calls.
    pub(super) fn record(
        &mut self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        reads: &FrameReads<'_>,
    ) -> u32 {
        let written = self.written;
        let groups = &self.groups[written];
        let stages = reads.stages;
        let depth: Covering<'_> = (
            &stages.depth,
            &self.depth_group,
            &[&self.depths[written], &self.guide],
        );
        let after_hidden: [Covering<'_>; PASSES - HIDDEN_PASS - 1] = [
            (
                &stages.march,
                &groups.march,
                &[&self.found, &self.slots[written]],
            ),
            (
                &stages.temporal,
                &groups.temporal,
                &[&self.histories[written]],
            ),
            (&stages.rows, &groups.rows, &[&self.rows]),
            (&stages.columns, &groups.columns, &[&self.filtered]),
        ];
        record_covering(encoder, timer, reads, DEPTH_PASS, depth);
        let hidden_draws = self.record_hidden(encoder, timer, reads, groups);
        for (index, covering) in (HIDDEN_PASS + 1..).zip(after_hidden) {
            record_covering(encoder, timer, reads, index, covering);
        }
        self.written = 1 - written;
        self.has_history = true;
        hidden_draws + (PASSES - 1) as u32
    }

    /// Records the `hidden` pass, drawing the sprites again through `groups`; returns its draw calls.
    fn record_hidden(
        &self,
        encoder: &mut CommandEncoder,
        timer: &mut GpuTimer,
        reads: &FrameReads<'_>,
        groups: &Groups,
    ) -> u32 {
        let mut pass = begin_pass(
            encoder,
            timer,
            HIDDEN_PASS,
            &[&self.hidden],
            NOTHING_HIDDEN,
            Some(&self.hidden_depth),
        );
        // The screen's own size in pixels of the shadows: where the screen is odd, the images reach half a pixel
        // beyond it, which the sprites must not be stretched over.
        let viewport = self.screen.max(UVec2::ONE).as_vec2() / self.scale as f32;
        pass.set_viewport(0.0, 0.0, viewport.x, viewport.y, 0.0, 1.0);
        pass.set_bind_group(SHADOW_GROUP, &groups.hidden, &[]);
        reads
            .sprites
            .draw(&mut pass, &reads.stages.hidden.pipelines, reads.view)
    }
}

/// A pass of the shadows drawing a triangle covering its images: its stage, its bind group, the images.
type Covering<'a> = (&'a Stage, &'a BindGroup, &'a [&'a TextureView]);

/// Records `covering` as pass `index` of the shadows, reading `reads`.
fn record_covering(
    encoder: &mut CommandEncoder,
    timer: &mut GpuTimer,
    reads: &FrameReads<'_>,
    index: usize,
    (stage, group, targets): Covering<'_>,
) {
    let mut pass = begin_pass(encoder, timer, index, targets, CLEARED, None);
    stage.draw(&mut pass, reads, group);
}

/// Begins pass `index` of the shadows, drawing into `targets`, cleared to `clear`, testing against `depth` if
/// given, cleared to the farthest.
fn begin_pass<'a>(
    encoder: &'a mut CommandEncoder,
    timer: &mut GpuTimer,
    index: usize,
    targets: &[&TextureView],
    clear: Color,
    depth: Option<&TextureView>,
) -> RenderPass<'a> {
    let mut attachments: [Option<RenderPassColorAttachment>; MAX_ATTACHMENTS] = [None, None];
    for (attachment, view) in attachments.iter_mut().zip(targets) {
        *attachment = Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(clear),
                store: StoreOp::Store,
            },
        });
    }
    encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some(SHADOWS_ZONE),
        color_attachments: &attachments[..targets.len()],
        depth_stencil_attachment: depth.map(|view| RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(Operations {
                load: LoadOp::Clear(FAR_DEPTH),
                store: StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: timer.span_pass(SHADOWS_ZONE, index, PASSES),
        ..RenderPassDescriptor::default()
    })
}

/// `views` as bindings, in order.
fn resources<'a>(views: &[&'a TextureView]) -> Vec<BindingResource<'a>> {
    views
        .iter()
        .map(|view| BindingResource::TextureView(view))
        .collect()
}
