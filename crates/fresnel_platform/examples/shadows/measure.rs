//! The measurement series: the shadows off, then at each count of steps, VSync off. The series first lets the
//! bench settle for [`SETTLE_SECS`] (the content loads); the bench stands still but for the walking model: each
//! step settles for [`WARMUP_FRAMES`] and is measured over [`MEASURED_FRAMES`]. Each step logs its figures; the
//! series ends with a table to paste into `docs/performance.md`, and gives back the shadows and VSync.

use fresnel_app::FrameTime;
use fresnel_core::info;
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_input::{Actions, Bindings, ButtonAction, ButtonInput, KeyCode};
use fresnel_platform::{FramePacing, LastFrameProfile, WindowState};
use fresnel_render::Shadows;

use crate::frame_samples::{FrameSamples, pass_headings};
use crate::series::{Length, Progress, Steps};

/// Seconds the bench settles before the first step: the content loads.
const SETTLE_SECS: f32 = 3.0;
/// Frames each step settles before it is measured: the GPU's timings arrive a few frames late.
const WARMUP_FRAMES: u32 = 120;
/// Frames each step is measured over.
const MEASURED_FRAMES: u32 = 600;
/// Milliseconds in a second.
const MILLIS_PER_SEC: f64 = 1e3;

/// The shadows' steps each step of the series measures, in order: `None` for the shadows off.
const CASES: [Option<u32>; 6] = [
    None,
    Some(8),
    Some(16),
    Some(Shadows::DEFAULT_STEPS),
    Some(32),
    Some(64),
];

const MEASURE: ButtonAction = ButtonAction::new("demo.measure");

/// `shadows` as `case` sets them.
fn case_shadows(case: Option<u32>, shadows: Shadows) -> Shadows {
    Shadows {
        is_enabled: case.is_some(),
        steps: case.unwrap_or(shadows.steps),
        ..shadows
    }
}

/// How the table names `case`.
fn describe(case: Option<u32>) -> String {
    case.map_or_else(|| "off".to_owned(), |steps| format!("{steps} steps"))
}

/// Binds M to start the series, or stop it.
pub fn bind(bindings: &mut Bindings) {
    bindings.bind_button(MEASURE, ButtonInput::Key(KeyCode::KeyM));
}

/// What the series changes, to give back when it ends.
#[derive(Clone, Copy)]
struct Before {
    shadows: Shadows,
    pacing: FramePacing,
}

/// The measurement series, the samples of the step measured and the figures of the steps it measured.
pub struct Series {
    steps: Steps,
    /// Seconds left before the first step, while the bench settles.
    settling_secs: Option<f32>,
    /// Whether the series starts at the first frame.
    is_starting: bool,
    before: Option<Before>,
    samples: FrameSamples,
    rows: Vec<String>,
}
impl Resource for Series {}

impl Default for Series {
    fn default() -> Self {
        Self {
            steps: Steps::new(CASES.len(), WARMUP_FRAMES, Length::Frames(MEASURED_FRAMES)),
            settling_secs: None,
            is_starting: false,
            before: None,
            samples: FrameSamples::default(),
            rows: Vec::new(),
        }
    }
}

impl Series {
    /// A series starting at the first frame.
    pub fn starting() -> Self {
        Self {
            is_starting: true,
            ..Self::default()
        }
    }

    /// Starts the series, VSync off; one under way is stopped instead, and what it changed given back.
    pub fn start_or_stop(&mut self, shadows: &mut Shadows, pacing: &mut FramePacing) {
        if self.before.is_some() {
            info!("measurement stopped");
            self.steps.stop();
            self.settling_secs = None;
            self.give_back(shadows, pacing);
            return;
        }
        info!(
            "measuring the shadows: {SETTLE_SECS} s of settling, then {WARMUP_FRAMES} warm-up frames and {MEASURED_FRAMES} measured frames per step; \
             keep the picture shown (F4) and the overlay hidden (F3), which costs time too"
        );
        self.before = Some(Before {
            shadows: *shadows,
            pacing: *pacing,
        });
        pacing.is_vsync_enabled = false;
        pacing.max_frame_rate = None;
        self.rows.clear();
        self.settling_secs = Some(SETTLE_SECS);
    }

    /// Gives back what the series changed: the shadows and VSync.
    fn give_back(&mut self, shadows: &mut Shadows, pacing: &mut FramePacing) {
        if let Some(before) = self.before.take() {
            *shadows = before.shadows;
            *pacing = before.pacing;
        }
    }
}

/// Starts the series when M is pressed, or stops it, then moves it on by the previous frame's profile
/// (presentation).
pub fn measure(
    actions: Res<Actions>,
    profile: Res<LastFrameProfile>,
    time: Res<FrameTime>,
    window: Res<WindowState>,
    mut series: ResMut<Series>,
    mut shadows: ResMut<Shadows>,
    mut pacing: ResMut<FramePacing>,
) {
    if actions.just_pressed(MEASURE) || series.is_starting {
        series.is_starting = false;
        series.start_or_stop(&mut shadows, &mut pacing);
    }
    let Some(before) = series.before else {
        return;
    };
    if let Some(secs) = &mut series.settling_secs {
        *secs -= time.frame_secs();
        if *secs > 0.0 {
            return;
        }
        series.settling_secs = None;
        series.steps.start();
    }
    match series.steps.advance(time.frame_secs()) {
        Progress::Idle | Progress::WarmUp => {}
        Progress::Order { step } => {
            let case = CASES[step];
            info!("measuring the shadows {}", describe(case));
            *shadows = case_shadows(case, before.shadows);
            series.samples = FrameSamples::default();
        }
        Progress::Measure { step, is_last } => {
            series.samples.add(profile.profile(), time.frame_secs());
            if !is_last {
                return;
            }
            let frames = &series.samples;
            let frame_millis = frames.frame_millis();
            let row = format!(
                "| {}×{} | {} | {frame_millis:.2} | {:.0} |{} {:.3} |",
                window.width(),
                window.height(),
                describe(CASES[step]),
                MILLIS_PER_SEC / frame_millis,
                frames.pass_cells(),
                frames.gpu_frame_millis(),
            );
            info!("{row}");
            series.rows.push(row);
            if step + 1 < CASES.len() {
                return;
            }
            let (passes, rule) = pass_headings();
            info!("measurement done:");
            info!("| Resolution | Shadows | Frame (ms) | FPS |{passes} GPU frame (ms) |");
            info!("|---|---|---|---|{rule}---|");
            for row in &series.rows {
                info!("{row}");
            }
            series.give_back(&mut shadows, &mut pacing);
        }
    }
}
