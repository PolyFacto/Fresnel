//! The measurement series: every quality preset in turn, with the autopilot walking the nave and firing, VSync off.
//! The series first lets the scene settle for [`SETTLE_SECS`] (the content loads, orbs fill the nave), then each
//! preset settles for [`WARMUP_FRAMES`] and is measured over one lap of the autopilot's round: each sees the same
//! stretches of the nave, the same orbs. Each preset logs its figures; the
//! series ends with a table to paste into `docs/performance.md`, and gives back the quality, VSync and the controls.

use fresnel_app::FrameTime;
use fresnel_core::info;
use fresnel_core::profile::FrameProfile;
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_platform::{FramePacing, LastFrameProfile, WindowState};
use fresnel_render::{QualityPreset, RenderQuality};

use crate::frame_samples::{FrameSamples, pass_headings};
use crate::player::{self, Autopilot};
use crate::series::{Length, Progress, Steps};

/// Seconds the scene settles before the first preset: the content loads, the autopilot's orbs fill the nave.
const SETTLE_SECS: f32 = 5.0;
/// Frames each preset settles before it is measured: its images are made, the GPU's timings arrive a few frames
/// late.
const WARMUP_FRAMES: u32 = 120;
/// The counter of the point lights lighting the frame.
const LIGHTS_COUNTER: &str = "render.lights";
/// Milliseconds in a second.
const MILLIS_PER_SEC: f64 = 1e3;

const MEASURE: ButtonAction = ButtonAction::new("demo.measure");

/// Binds M to start the series, or stop it.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(MEASURE, ButtonInput::Key(KeyCode::KeyM));
}

/// What the series changes, to give back when it ends.
#[derive(Clone, Copy)]
struct Before {
    quality: RenderQuality,
    pacing: FramePacing,
}

/// The measurement series, the samples of the preset measured and the figures of the presets it measured.
pub struct Series {
    steps: Steps,
    /// Seconds left before the first preset, while the scene settles.
    settling_secs: Option<f32>,
    before: Option<Before>,
    samples: Samples,
    figures: Vec<Figures>,
}
impl Resource for Series {}

impl Default for Series {
    fn default() -> Self {
        Self {
            steps: Steps::new(
                QualityPreset::ALL.len(),
                WARMUP_FRAMES,
                Length::Secs(player::round_secs()),
            ),
            settling_secs: None,
            before: None,
            samples: Samples::default(),
            figures: Vec::new(),
        }
    }
}

impl Series {
    /// Starts the series; one under way is stopped instead, and what it changed given back, through `controls`.
    fn start_or_stop(&mut self, controls: &mut Controls<'_>) {
        if self.before.is_some() {
            info!("measurement stopped");
            self.steps.stop();
            self.settling_secs = None;
            self.give_back(controls);
            return;
        }
        self.start();
    }

    /// Starts the series.
    pub fn start(&mut self) {
        info!(
            "measuring every preset: {SETTLE_SECS} s of settling, then {WARMUP_FRAMES} warm-up frames and a lap \
             of the autopilot's round ({:.1} s) each; keep the picture shown (F4) and the overlay hidden (F3), \
             which costs time too",
            player::round_secs()
        );
        self.settling_secs = Some(SETTLE_SECS);
        self.figures.clear();
    }

    /// Moves the series on by `frame`; sets the quality, VSync and the autopilot as it goes.
    fn advance(&mut self, frame: &Frame<'_>, controls: &mut Controls<'_>) {
        if let Some(secs) = &mut self.settling_secs {
            if self.before.is_none() {
                self.before = Some(Before {
                    quality: *controls.quality,
                    pacing: *controls.pacing,
                });
                controls.pacing.is_vsync_enabled = false;
                controls.pacing.max_frame_rate = None;
                controls.autopilot.is_flying = true;
            }
            *secs -= frame.secs;
            if *secs > 0.0 {
                return;
            }
            self.settling_secs = None;
            self.steps.start();
        }
        match self.steps.advance(frame.secs) {
            Progress::Idle | Progress::WarmUp => {}
            Progress::Order { step } => {
                let preset = QualityPreset::ALL[step];
                info!("measuring {preset}");
                *controls.quality = preset.quality();
                self.samples = Samples::default();
            }
            Progress::Measure { step, is_last } => {
                self.samples.add(frame.profile, frame.secs);
                if !is_last {
                    return;
                }
                let figures = Figures {
                    size: frame.size,
                    preset: QualityPreset::ALL[step],
                    samples: self.samples,
                };
                info!("{}", figures.table_row());
                self.figures.push(figures);
                if step + 1 == QualityPreset::ALL.len() {
                    self.finish(controls);
                }
            }
        }
    }

    /// Logs the table and gives back what the series changed.
    fn finish(&mut self, controls: &mut Controls<'_>) {
        let (passes, rule) = pass_headings();
        info!("measurement done:");
        info!(
            "| Resolution | Preset | Frame (ms) | FPS |{passes} GPU frame (ms) | Point lights in view |"
        );
        info!("|---|---|---|---|{rule}---|---|");
        for figures in &self.figures {
            info!("{}", figures.table_row());
        }
        self.give_back(controls);
    }

    /// Gives back what the series changed: the quality, VSync and the controls.
    fn give_back(&mut self, controls: &mut Controls<'_>) {
        if let Some(before) = self.before.take() {
            *controls.quality = before.quality;
            *controls.pacing = before.pacing;
        }
        controls.autopilot.is_flying = false;
    }
}

/// A frame as the series sees it.
struct Frame<'a> {
    profile: &'a FrameProfile,
    /// Its real duration.
    secs: f32,
    /// The window's physical pixels.
    size: (u32, u32),
}

/// What the series sets.
struct Controls<'a> {
    quality: &'a mut RenderQuality,
    pacing: &'a mut FramePacing,
    autopilot: &'a mut Autopilot,
}

/// What the measured frames of one preset added up to.
#[derive(Clone, Copy, Default)]
struct Samples {
    frames: FrameSamples,
    lights: u64,
}

impl Samples {
    fn add(&mut self, profile: &FrameProfile, frame_secs: f32) {
        self.frames.add(profile, frame_secs);
        self.lights += profile.counter(LIGHTS_COUNTER).unwrap_or_default();
    }
}

/// The figures of one preset.
struct Figures {
    size: (u32, u32),
    preset: QualityPreset,
    samples: Samples,
}

impl Figures {
    fn table_row(&self) -> String {
        let frames = &self.samples.frames;
        let frame_millis = frames.frame_millis();
        format!(
            "| {}×{} | {} | {frame_millis:.2} | {:.0} |{} {:.3} | {:.1} |",
            self.size.0,
            self.size.1,
            self.preset,
            MILLIS_PER_SEC / frame_millis,
            frames.pass_cells(),
            frames.gpu_frame_millis(),
            self.samples.lights as f64 / frames.frames(),
        )
    }
}

/// The resources the series sets.
type ControlsParam<'w> = (
    ResMut<'w, RenderQuality>,
    ResMut<'w, FramePacing>,
    ResMut<'w, Autopilot>,
);

/// Starts the series when M is pressed, or stops it, then moves it on by the previous frame's profile (presentation).
pub fn measure(
    actions: Res<Actions>,
    profile: Res<LastFrameProfile>,
    time: Res<FrameTime>,
    window: Res<WindowState>,
    mut series: ResMut<Series>,
    (mut quality, mut pacing, mut autopilot): ControlsParam<'_>,
) {
    let mut controls = Controls {
        quality: &mut quality,
        pacing: &mut pacing,
        autopilot: &mut autopilot,
    };
    if actions.just_pressed(MEASURE) {
        series.start_or_stop(&mut controls);
    }
    let frame = Frame {
        profile: profile.profile(),
        secs: time.frame_secs(),
        size: (window.width(), window.height()),
    };
    series.advance(&frame, &mut controls);
}
