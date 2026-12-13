//! The profiling overlay, with the `profiling` feature: the engine's performance drawn over the frame, shown
//! and hidden by a key (ADR 0015, ADR 0031).
//!
//! The windowed runner reports each frame's profile ([`ProfilingOverlay::record`]); the overlay keeps the times
//! of the last frames for its graph, and sums the profiles into the text it refreshes a few times per second.
//! The renderer then draws it in its own render pass, after the frame's: the sprite pipeline in the window's
//! pixels, with the engine's bitmap font (`hud`). Hidden, it records and draws nothing.

mod history;
mod layout;
mod summary;

use std::time::Duration;

use fresnel_core::info;
use fresnel_core::math::UVec2;
use fresnel_core::profile::FrameProfile;
use fresnel_core::profile_scope;
use fresnel_ecs::World;
use wgpu::{CommandEncoder, Device, Queue, TextureFormat, TextureView};

use crate::gpu_textures::GpuTextures;
use crate::gpu_timer::GpuTimer;
use crate::hud::{Hud, HudPass, scale_for};
use crate::output_pass::DebugView;
use crate::quality::RenderQuality;
use history::{FrameHistory, FrameSample};
use layout::{Shown, draw_overlay};
use summary::Summary;

/// The overlay's CPU zones (recording a frame, laying the overlay out) and its GPU pass.
pub(crate) const OVERLAY: &str = "render.overlay";

/// Real time between two refreshes of the overlay's text: often enough to follow changes, seldom enough to
/// read.
const REFRESH_INTERVAL: Duration = Duration::from_millis(500);

/// The profiling overlay: whether it shows, what it measured, and how it is drawn.
pub(crate) struct ProfilingOverlay {
    is_visible: bool,
    history: FrameHistory,
    summary: Summary,
    /// Real time since the text was last refreshed.
    since_refresh: Duration,
    hud: Hud,
    /// Where lines are formatted, kept from frame to frame.
    text: String,
    pass: HudPass,
}

impl ProfilingOverlay {
    /// The overlay, hidden, drawing into images of `format` with a texture bound as `textures` bind theirs.
    pub(crate) fn new(
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        textures: &GpuTextures,
    ) -> Self {
        Self {
            is_visible: false,
            history: FrameHistory::new(),
            summary: Summary::default(),
            since_refresh: Duration::ZERO,
            hud: Hud::default(),
            text: String::new(),
            pass: HudPass::new(OVERLAY, device, queue, format, textures),
        }
    }

    /// Shows the overlay, starting from no measurement, or hides it.
    pub(crate) fn toggle(&mut self) {
        self.is_visible = !self.is_visible;
        if self.is_visible {
            self.history.clear();
            self.summary.clear();
            // The first frame recorded refreshes the text at once.
            self.since_refresh = REFRESH_INTERVAL;
        }
        info!(
            "profiling overlay {}",
            if self.is_visible { "shown" } else { "hidden" }
        );
    }

    /// Adds the profile of a frame that lasted `frame`, if the overlay shows.
    pub(crate) fn record(&mut self, profile: &FrameProfile, frame: Duration) {
        if !self.is_visible {
            return;
        }
        profile_scope!(OVERLAY);
        self.history.push(FrameSample::of(profile, frame));
        self.summary.add(profile);
        self.since_refresh += frame;
        if self.since_refresh >= REFRESH_INTERVAL {
            self.summary.refresh(&self.history);
            self.since_refresh = Duration::ZERO;
        }
    }

    /// Lays the overlay out for a window of `viewport` physical pixels, the frame drawn at `quality` and showing
    /// `view`, the volumes of `world` weighed, and copies it to the GPU, if it shows.
    pub(crate) fn prepare(
        &mut self,
        device: &Device,
        queue: &Queue,
        viewport: UVec2,
        quality: &RenderQuality,
        view: DebugView,
        world: &World,
    ) {
        if !self.is_visible {
            return;
        }
        profile_scope!(OVERLAY);
        self.hud.begin(scale_for(viewport.y));
        draw_overlay(
            &mut self.hud,
            self.summary.report(),
            &self.history,
            Shown {
                quality,
                view,
                world,
            },
            &mut self.text,
        );
        self.pass
            .prepare(device, queue, viewport, self.hud.instances());
    }

    /// Records the overlay's render pass over `target`, timed by `timer`, if it shows; returns the draw calls
    /// made.
    pub(crate) fn draw(
        &self,
        encoder: &mut CommandEncoder,
        target: &TextureView,
        timer: &mut GpuTimer,
    ) -> u32 {
        if !self.is_visible {
            return 0;
        }
        self.pass.draw(encoder, target, timer)
    }
}

/// Real profiles for the tests: the profiler's state is global, so its tests take turns.
#[cfg(test)]
pub(crate) mod test_profile {
    use std::sync::{Mutex, PoisonError};

    use fresnel_core::profile::{FrameProfile, collect_frame};

    /// Held while a test records and collects.
    static PROFILER: Mutex<()> = Mutex::new(());

    /// The profile of a frame in which a thread named `thread` ran `record`; zones other tests recorded on
    /// their own threads meanwhile may be in it too.
    pub(crate) fn profile_of(thread: &str, record: impl FnOnce() + Send) -> FrameProfile {
        let _turn = PROFILER.lock().unwrap_or_else(PoisonError::into_inner);
        let mut profile = FrameProfile::new();
        // Starts from a clean slate: what was recorded before belongs to no frame of the test.
        collect_frame(&mut profile);
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name(thread.to_owned())
                .spawn_scoped(scope, record)
                .expect("the OS creates the thread")
                .join()
                .expect("the recording does not panic");
        });
        collect_frame(&mut profile);
        profile
    }
}
