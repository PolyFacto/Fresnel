//! The measurement series: for each step of [`STEPS`], the sparks are replaced, with the limits of the light
//! culling raised to take them all, the frames settle for [`WARMUP_FRAMES`], then [`MEASURED_FRAMES`] are
//! measured. Each step logs its figures; the series ends with a table to paste into `docs/performance.md`.
//!
//! The figures come from the profile of each frame (`LastFrameProfile`): the frame's real duration, the GPU's
//! time for the culling and the lighting passes and for the whole frame (measured a few frames late), the CPU's
//! time gathering the lights (the system `render.lights`), the lights lighting the frame and what the culling
//! found.

use fresnel_core::info;
use fresnel_core::profile::FrameProfile;
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_platform::{LastFrameProfile, WindowState};
use fresnel_render::LightCulling;

use crate::controls::SparkOrder;

/// The steps measured, in turn: sparks, and whether the culling is on. Every light at every pixel costs too much
/// beyond a few thousand to be worth measuring.
const STEPS: [(u32, bool); 8] = [
    (256, true),
    (256, false),
    (1_024, true),
    (1_024, false),
    (4_096, true),
    (4_096, false),
    (16_384, true),
    (65_536, true),
];
/// Frames each step waits before measuring: the sparks spawn at the next tick, the GPU's timings arrive a few
/// frames late.
const WARMUP_FRAMES: u32 = 60;
/// Frames measured at each step.
const MEASURED_FRAMES: u32 = 300;
/// Lights a tile lists while measuring: the most any step's tiles are touched by, so that none overflows.
const MEASURED_LIGHTS_PER_TILE: u32 = 1_024;
/// Zones and counters read in the frames' profiles.
const CULLING_PASS: &str = "render.light_culling";
const LIGHTING_PASS: &str = "render.lighting";
const GATHER_ZONE: &str = "render.lights";
const GPU_FRAME_COUNTER: &str = "render.gpu_frame_ns";
const LIGHTS_COUNTER: &str = "render.lights";
const MOST_PER_TILE_COUNTER: &str = "render.lights_per_tile_max";
/// Nanoseconds in a millisecond.
const NANOS_PER_MILLI: f64 = 1e6;

/// Where the series stands.
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    /// Step `step` is to be ordered.
    Order { step: usize },
    /// Step `step` settles for `frames_left` more frames.
    WarmUp { step: usize, frames_left: u32 },
    /// Step `step` is measured for `frames_left` more frames.
    Measure {
        step: usize,
        frames_left: u32,
        samples: Samples,
    },
}

/// The measurement series, and the figures of the steps it measured.
#[derive(Default)]
pub struct Series {
    stage: Stage,
    figures: Vec<Figures>,
}
impl Resource for Series {}

impl Series {
    /// Starts the series from its first step; logs where it stands instead if one is under way.
    pub fn start(&mut self) {
        let (Stage::Order { step } | Stage::WarmUp { step, .. } | Stage::Measure { step, .. }) =
            self.stage
        else {
            info!(
                "measuring {} steps of {WARMUP_FRAMES} warm-up frames then {MEASURED_FRAMES} frames: keep the \
                 picture shown (F4) and the overlay hidden (F3), which costs time too",
                STEPS.len()
            );
            self.stage = Stage::Order { step: 0 };
            self.figures.clear();
            return;
        };
        info!(
            "measurement under way: step {} of {}",
            step + 1,
            STEPS.len()
        );
    }

    /// Stops the series under way, if any, and gives `culling` back its default limits.
    pub fn stop(&mut self, culling: &mut LightCulling) {
        if !matches!(self.stage, Stage::Idle) {
            info!("measurement stopped");
            self.stage = Stage::Idle;
            *culling = LightCulling::default();
        }
    }

    /// Moves the series on by the frame `profile` measured, which lasted `frame_secs`, at `size` pixels.
    fn advance(&mut self, frame: &Frame<'_>, order: &mut SparkOrder, culling: &mut LightCulling) {
        match &mut self.stage {
            Stage::Idle => {}
            Stage::Order { step } => {
                let (count, is_culled) = STEPS[*step];
                *culling = LightCulling {
                    max_point_lights: count,
                    max_lights_per_tile: MEASURED_LIGHTS_PER_TILE,
                    is_enabled: is_culled,
                };
                order.order(count);
                self.stage = Stage::WarmUp {
                    step: *step,
                    frames_left: WARMUP_FRAMES,
                };
            }
            Stage::WarmUp { step, frames_left } => {
                *frames_left -= 1;
                if *frames_left == 0 {
                    self.stage = Stage::Measure {
                        step: *step,
                        frames_left: MEASURED_FRAMES,
                        samples: Samples::default(),
                    };
                }
            }
            Stage::Measure {
                step,
                frames_left,
                samples,
            } => {
                samples.add(frame.profile, frame.secs);
                *frames_left -= 1;
                if *frames_left == 0 {
                    let figures = samples.figures(STEPS[*step], frame.size);
                    info!("{}", figures.table_row());
                    self.figures.push(figures);
                    self.stage = match *step + 1 {
                        next if next < STEPS.len() => Stage::Order { step: next },
                        _ => {
                            self.log_table();
                            *culling = LightCulling::default();
                            Stage::Idle
                        }
                    };
                }
            }
        }
    }

    /// Logs the figures of every step as a Markdown table.
    fn log_table(&self) {
        info!("measurement done:");
        info!(
            "| Resolution | Lights | Culling | Frame (ms) | `render.light_culling` (ms) | `render.lighting` (ms) | GPU frame (ms) | Most lights in a tile | Gathering, CPU (ms) |"
        );
        info!("|---|---|---|---|---|---|---|---|---|");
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

/// What the measured frames of one step added up to, in nanoseconds unless said otherwise.
#[derive(Default)]
struct Samples {
    frames: u32,
    frame_secs: f64,
    culling: u64,
    lighting: u64,
    gathering: u64,
    gpu_frames: u64,
    gpu_frame: u64,
    lights: u64,
    most_per_tile: u64,
}

impl Samples {
    fn add(&mut self, profile: &FrameProfile, frame_secs: f32) {
        self.frames += 1;
        self.frame_secs += f64::from(frame_secs);
        let pass = |name| {
            profile
                .gpu_zones()
                .iter()
                .filter(|zone| zone.name() == name)
                .map(|zone| zone.duration_nanos())
                .sum::<u64>()
        };
        self.culling += pass(CULLING_PASS);
        self.lighting += pass(LIGHTING_PASS);
        self.gathering += profile.zone_nanos(GATHER_ZONE);
        if let Some(nanos) = profile.counter(GPU_FRAME_COUNTER) {
            self.gpu_frame += nanos;
            self.gpu_frames += 1;
        }
        self.lights += profile.counter(LIGHTS_COUNTER).unwrap_or_default();
        self.most_per_tile = self
            .most_per_tile
            .max(profile.counter(MOST_PER_TILE_COUNTER).unwrap_or_default());
    }

    /// The figures of `(lights, is_culled)` at `size` pixels.
    fn figures(&self, (lights, is_culled): (u32, bool), size: (u32, u32)) -> Figures {
        let frames = f64::from(self.frames.max(1));
        let millis = |nanos: u64, count: f64| nanos as f64 / count / NANOS_PER_MILLI;
        Figures {
            size,
            lights,
            is_culled,
            lights_shown: self.lights as f64 / frames,
            frame_millis: self.frame_secs * 1e3 / frames,
            culling_millis: millis(self.culling, frames),
            lighting_millis: millis(self.lighting, frames),
            gpu_frame_millis: millis(self.gpu_frame, self.gpu_frames.max(1) as f64),
            most_per_tile: self.most_per_tile,
            gathering_millis: millis(self.gathering, frames),
        }
    }
}

/// The figures of one step, per frame.
struct Figures {
    size: (u32, u32),
    lights: u32,
    is_culled: bool,
    /// Lights lighting the frame, on average: those in view.
    lights_shown: f64,
    frame_millis: f64,
    culling_millis: f64,
    lighting_millis: f64,
    gpu_frame_millis: f64,
    most_per_tile: u64,
    gathering_millis: f64,
}

impl Figures {
    fn table_row(&self) -> String {
        format!(
            "| {}×{} | {} ({:.0} in view) | {} | {:.2} | {:.3} | {:.3} | {:.3} | {} | {:.3} |",
            self.size.0,
            self.size.1,
            self.lights,
            self.lights_shown,
            if self.is_culled { "on" } else { "off" },
            self.frame_millis,
            self.culling_millis,
            self.lighting_millis,
            self.gpu_frame_millis,
            self.most_per_tile,
            self.gathering_millis,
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
    mut culling: ResMut<LightCulling>,
) {
    let frame = Frame {
        profile: profile.profile(),
        secs: time.frame_secs(),
        size: (window.width(), window.height()),
    };
    series.advance(&frame, &mut order, &mut culling);
}
