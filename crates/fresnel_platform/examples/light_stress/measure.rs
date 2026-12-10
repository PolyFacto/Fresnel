//! The measurement series: for each step of [`STEPS`], the sparks are replaced, with the limits of the light
//! culling raised to take them all, the bloom at the step's resolution and the step's anti-aliasing, the frames
//! settle for
//! [`WARMUP_FRAMES`], then [`MEASURED_FRAMES`] are measured. Each step logs its figures; the series ends with a
//! table to paste into `docs/performance.md`.
//!
//! The figures come from the profile of each frame (`LastFrameProfile`): the frame's real duration, the GPU's
//! time for each pass and for the whole frame (`frame_samples.rs`), the CPU's time gathering the lights (the
//! system `render.lights`), the lights lighting the frame and what the culling found.

use fresnel_core::info;
use fresnel_core::profile::FrameProfile;
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_platform::{LastFrameProfile, WindowState};
use fresnel_render::{AntiAliasing, BloomResolution, LightCulling, RenderQuality};

use crate::controls::SparkOrder;
use crate::frame_samples::{FrameSamples, pass_headings, per_frame_millis};
use crate::series::{Length, Progress, Steps};

/// A step of the series.
#[derive(Clone, Copy)]
struct Step {
    sparks: u32,
    is_culled: bool,
    /// The bloom's resolution, `None` when it is off. The bloom costs the same whatever the lights.
    bloom: Option<BloomResolution>,
    /// The anti-aliasing, which costs the same whatever the lights.
    anti_aliasing: AntiAliasing,
}

impl Step {
    const fn new(sparks: u32, is_culled: bool) -> Self {
        Self {
            sparks,
            is_culled,
            bloom: Some(BloomResolution::Half),
            anti_aliasing: AntiAliasing::Smaa,
        }
    }

    /// The step of 1,024 lights, culled, the bloom at half the resolution, with `anti_aliasing`.
    const fn anti_aliased(anti_aliasing: AntiAliasing) -> Self {
        Self {
            anti_aliasing,
            ..Self::new(1_024, true)
        }
    }
}

/// The steps measured, in turn. Every light at every pixel costs too much beyond a few thousand to be worth
/// measuring; the bloom at a quarter resolution and off, FXAA, TAA and no anti-aliasing are measured once.
const STEPS: [Step; 13] = [
    Step::new(256, true),
    Step::new(256, false),
    Step::new(1_024, true),
    Step::new(1_024, false),
    Step::new(4_096, true),
    Step::new(4_096, false),
    Step::new(16_384, true),
    Step::new(65_536, true),
    Step {
        bloom: Some(BloomResolution::Quarter),
        ..Step::new(1_024, true)
    },
    Step {
        bloom: None,
        ..Step::new(1_024, true)
    },
    Step::anti_aliased(AntiAliasing::Fxaa),
    Step::anti_aliased(AntiAliasing::Taa),
    Step::anti_aliased(AntiAliasing::Off),
];
/// Frames each step waits before measuring: the sparks spawn at the next tick, the GPU's timings arrive a few
/// frames late.
const WARMUP_FRAMES: u32 = 60;
/// Frames measured at each step.
const MEASURED_FRAMES: u32 = 300;
/// Lights a tile lists while measuring: the most any step's tiles are touched by, so that none overflows.
const MEASURED_LIGHTS_PER_TILE: u32 = 1_024;
/// Zones and counters read in the frames' profiles, besides the passes'.
const GATHER_ZONE: &str = "render.lights";
const LIGHTS_COUNTER: &str = "render.lights";
const MOST_PER_TILE_COUNTER: &str = "render.lights_per_tile_max";

/// The measurement series, the samples of the step measured and the figures of the steps it measured.
pub struct Series {
    steps: Steps,
    samples: Samples,
    figures: Vec<Figures>,
}
impl Resource for Series {}

impl Default for Series {
    fn default() -> Self {
        Self {
            steps: Steps::new(STEPS.len(), WARMUP_FRAMES, Length::Frames(MEASURED_FRAMES)),
            samples: Samples::default(),
            figures: Vec::new(),
        }
    }
}

impl Series {
    /// Starts the series from its first step; logs where it stands instead if one is under way.
    pub fn start(&mut self) {
        if let Some(step) = self.steps.current() {
            info!(
                "measurement under way: step {} of {}",
                step + 1,
                STEPS.len()
            );
            return;
        }
        info!(
            "measuring {} steps of {WARMUP_FRAMES} warm-up frames then {MEASURED_FRAMES} frames: keep the \
             picture shown (F4) and the overlay hidden (F3), which costs time too",
            STEPS.len()
        );
        self.steps.start();
        self.figures.clear();
    }

    /// Stops the series under way, if any, and gives the `quality` back its default.
    pub fn stop(&mut self, quality: &mut RenderQuality) {
        if self.steps.stop() {
            info!("measurement stopped");
            *quality = RenderQuality::default();
        }
    }

    /// Moves the series on by `frame`, ordering sparks through `order` and setting `quality` for each step.
    fn advance(&mut self, frame: &Frame<'_>, order: &mut SparkOrder, quality: &mut RenderQuality) {
        match self.steps.advance(frame.secs) {
            Progress::Idle | Progress::WarmUp => {}
            Progress::Order { step } => {
                let Step {
                    sparks,
                    is_culled,
                    bloom,
                    anti_aliasing,
                } = STEPS[step];
                *quality = RenderQuality {
                    anti_aliasing,
                    bloom,
                    light_culling: LightCulling {
                        max_point_lights: sparks,
                        max_lights_per_tile: MEASURED_LIGHTS_PER_TILE,
                        is_enabled: is_culled,
                    },
                    ..RenderQuality::default()
                };
                order.order(sparks);
                self.samples = Samples::default();
            }
            Progress::Measure { step, is_last } => {
                self.samples.add(frame.profile, frame.secs);
                if !is_last {
                    return;
                }
                let figures = Figures {
                    size: frame.size,
                    step: STEPS[step],
                    samples: self.samples,
                };
                info!("{}", figures.table_row());
                self.figures.push(figures);
                if step + 1 == STEPS.len() {
                    self.log_table();
                    *quality = RenderQuality::default();
                }
            }
        }
    }

    /// Logs the figures of every step as a Markdown table.
    fn log_table(&self) {
        let (passes, rule) = pass_headings();
        info!("measurement done:");
        info!(
            "| Resolution | Lights | Culling | Bloom | Anti-aliasing | Frame (ms) |{passes} GPU frame (ms) | Most lights in a tile | Gathering, CPU (ms) |"
        );
        info!("|---|---|---|---|---|---|{rule}---|---|---|");
        for figures in &self.figures {
            info!("{}", figures.table_row());
        }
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

/// What the measured frames of one step added up to: the frames' and passes' times, and the lights.
#[derive(Clone, Copy, Default)]
struct Samples {
    frames: FrameSamples,
    /// Nanoseconds gathering the lights on the CPU.
    gathering: u64,
    lights: u64,
    most_per_tile: u64,
}

impl Samples {
    fn add(&mut self, profile: &FrameProfile, frame_secs: f32) {
        self.frames.add(profile, frame_secs);
        self.gathering += profile.zone_nanos(GATHER_ZONE);
        self.lights += profile.counter(LIGHTS_COUNTER).unwrap_or_default();
        self.most_per_tile = self
            .most_per_tile
            .max(profile.counter(MOST_PER_TILE_COUNTER).unwrap_or_default());
    }
}

/// The figures of one step.
struct Figures {
    size: (u32, u32),
    step: Step,
    samples: Samples,
}

impl Figures {
    fn table_row(&self) -> String {
        let Samples {
            frames,
            gathering,
            lights,
            most_per_tile,
        } = &self.samples;
        format!(
            "| {}×{} | {} ({:.0} in view) | {} | {} | {} | {:.2} |{} {:.3} | {} | {:.3} |",
            self.size.0,
            self.size.1,
            self.step.sparks,
            *lights as f64 / frames.frames(),
            if self.step.is_culled { "on" } else { "off" },
            self.step
                .bloom
                .map_or_else(|| "off".to_owned(), |bloom| format!("{bloom:?}")),
            self.step.anti_aliasing,
            frames.frame_millis(),
            frames.pass_cells(),
            frames.gpu_frame_millis(),
            most_per_tile,
            per_frame_millis(*gathering, frames.frames()),
        )
    }
}

/// Moves the measurement series on by the previous frame's profile (presentation).
pub fn measure(
    profile: Res<LastFrameProfile>,
    time: Res<fresnel_app::FrameTime>,
    window: Res<WindowState>,
    mut series: ResMut<Series>,
    mut order: ResMut<SparkOrder>,
    mut quality: ResMut<RenderQuality>,
) {
    let frame = Frame {
        profile: profile.profile(),
        secs: time.frame_secs(),
        size: (window.width(), window.height()),
    };
    series.advance(&frame, &mut order, &mut quality);
}
