//! The measurement series: for each size of [`MEASURED_SIZES`], the horde is replaced, gathers for the warm-up
//! of the stress scene, then [`MEASURED_TICKS`] ticks of frames are measured. Each size logs its figures; the
//! series ends with a table to paste into `docs/performance.md`.
//!
//! The figures come from the profile of each frame (`LastFrameProfile`): the frame's real duration, the time of
//! a simulation tick (`app.tick`), the preparation of the sprites (the stage `render.prepare`), and the GPU's
//! time for a frame (`render.gpu_frame_ns`, measured a few frames late).

use fresnel_core::info;
use fresnel_core::profile::FrameProfile;
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_platform::LastFrameProfile;

use fresnel_app::FrameTime;

use crate::controls::HordeOrder;
use crate::horde::WARMUP_TICKS;

/// Sizes of the horde measured, in turn: the scale of the games targeted, then five and ten times more.
const MEASURED_SIZES: [u32; 3] = [10_000, 50_000, 100_000];
/// Ticks measured for each size: ten seconds of game at 60 Hz, as in the stress scene.
const MEASURED_TICKS: u64 = 600;
/// Zones and counters read in the frames' profiles.
const TICK_ZONE: &str = "app.tick";
const PREPARE_ZONE: &str = "render.prepare";
const TICKS_COUNTER: &str = "app.ticks";
const GPU_FRAME_COUNTER: &str = "render.gpu_frame_ns";
const SPRITES_COUNTER: &str = "render.sprites";
const DRAW_CALLS_COUNTER: &str = "render.draw_calls";
/// Percentile reported for the slow frames.
const SLOW_PERCENTILE: f64 = 0.99;
/// Nanoseconds in a second and in a millisecond.
const NANOS_PER_SEC: f64 = 1e9;
const NANOS_PER_MILLI: f64 = 1e6;

/// Where the series stands.
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    /// The horde of `MEASURED_SIZES[size]` is to be ordered.
    Order { size: usize },
    /// The horde of `MEASURED_SIZES[size]` gathers for `ticks_left` more ticks.
    WarmUp { size: usize, ticks_left: u64 },
    /// The horde of `MEASURED_SIZES[size]` is measured for `ticks_left` more ticks.
    Measure {
        size: usize,
        ticks_left: u64,
        samples: Samples,
    },
}

/// The measurement series, and the figures of the sizes it measured.
#[derive(Default)]
pub struct Series {
    stage: Stage,
    figures: Vec<Figures>,
}
impl Resource for Series {}

impl Series {
    /// Starts the series from its first size; logs where it stands instead if one is under way.
    pub fn start(&mut self) {
        let (Stage::Order { size } | Stage::WarmUp { size, .. } | Stage::Measure { size, .. }) =
            self.stage
        else {
            info!(
                "measuring {MEASURED_SIZES:?} enemies, {WARMUP_TICKS} warm-up ticks then {MEASURED_TICKS} ticks \
                 each: keep the camera on the whole arena (C) and the overlay hidden (F3), which costs time too"
            );
            self.stage = Stage::Order { size: 0 };
            self.figures.clear();
            return;
        };
        info!(
            "measurement under way: {} enemies, size {} of {}",
            MEASURED_SIZES[size],
            size + 1,
            MEASURED_SIZES.len()
        );
    }

    /// Stops the series under way, if any.
    pub fn stop(&mut self) {
        if !matches!(self.stage, Stage::Idle) {
            info!("measurement stopped");
            self.stage = Stage::Idle;
        }
    }

    /// Moves the series on by the frame `profile` measured, which lasted `frame_secs`.
    fn advance(&mut self, profile: &FrameProfile, frame_secs: f32, order: &mut HordeOrder) {
        let ticks = profile.counter(TICKS_COUNTER).unwrap_or_default();
        match &mut self.stage {
            Stage::Idle => {}
            Stage::Order { size } => {
                order.order(MEASURED_SIZES[*size]);
                self.stage = Stage::WarmUp {
                    size: *size,
                    ticks_left: WARMUP_TICKS,
                };
            }
            Stage::WarmUp { size, ticks_left } => {
                *ticks_left = ticks_left.saturating_sub(ticks);
                if *ticks_left == 0 {
                    self.stage = Stage::Measure {
                        size: *size,
                        ticks_left: MEASURED_TICKS,
                        samples: Samples::default(),
                    };
                }
            }
            Stage::Measure {
                size,
                ticks_left,
                samples,
            } => {
                samples.add(profile, frame_secs);
                *ticks_left = ticks_left.saturating_sub(ticks);
                if *ticks_left == 0 {
                    let figures = samples.figures(MEASURED_SIZES[*size]);
                    figures.log();
                    self.figures.push(figures);
                    self.stage = match *size + 1 {
                        next if next < MEASURED_SIZES.len() => Stage::Order { size: next },
                        _ => {
                            self.log_table();
                            Stage::Idle
                        }
                    };
                }
            }
        }
    }

    /// Logs the figures of every size as a Markdown table.
    fn log_table(&self) {
        info!("measurement done:");
        info!(
            "| Enemies | FPS | Frame, mean (ms) | Frame, 99th percentile (ms) | Tick (ms) | Preparation (ms) | GPU (ms) | Draw calls |"
        );
        info!("|---|---|---|---|---|---|---|---|");
        for figures in &self.figures {
            info!("{}", figures.table_row());
        }
    }
}

/// What the measured frames of one size added up to.
#[derive(Default)]
struct Samples {
    /// Each frame's real duration, in nanoseconds.
    frame_nanos: Vec<u64>,
    tick_nanos: u64,
    ticks: u64,
    prepare_nanos: u64,
    /// The GPU's frame times, and how many frames reported one.
    gpu_nanos: u64,
    gpu_frames: u64,
    sprites: u64,
    draw_calls: u64,
}

impl Samples {
    fn add(&mut self, profile: &FrameProfile, frame_secs: f32) {
        self.frame_nanos
            .push((f64::from(frame_secs) * NANOS_PER_SEC) as u64);
        self.tick_nanos += profile.zone_nanos(TICK_ZONE);
        self.ticks += profile.counter(TICKS_COUNTER).unwrap_or_default();
        self.prepare_nanos += profile.zone_nanos(PREPARE_ZONE);
        if let Some(gpu_nanos) = profile.counter(GPU_FRAME_COUNTER) {
            self.gpu_nanos += gpu_nanos;
            self.gpu_frames += 1;
        }
        self.sprites += profile.counter(SPRITES_COUNTER).unwrap_or_default();
        self.draw_calls += profile.counter(DRAW_CALLS_COUNTER).unwrap_or_default();
    }

    /// The figures of a horde of `enemy_count` enemies.
    fn figures(&mut self, enemy_count: u32) -> Figures {
        self.frame_nanos.sort_unstable();
        let frames = self.frame_nanos.len().max(1) as f64;
        let total_frame_nanos = self.frame_nanos.iter().sum::<u64>() as f64;
        let slow_index = ((self.frame_nanos.len() as f64 - 1.0) * SLOW_PERCENTILE).round() as usize;
        Figures {
            enemy_count,
            frames_per_second: frames * NANOS_PER_SEC / total_frame_nanos.max(1.0),
            frame_millis: total_frame_nanos / frames / NANOS_PER_MILLI,
            slow_frame_millis: self
                .frame_nanos
                .get(slow_index)
                .copied()
                .unwrap_or_default() as f64
                / NANOS_PER_MILLI,
            tick_millis: self.tick_nanos as f64 / self.ticks.max(1) as f64 / NANOS_PER_MILLI,
            prepare_millis: self.prepare_nanos as f64 / frames / NANOS_PER_MILLI,
            gpu_millis: (self.gpu_frames > 0)
                .then(|| self.gpu_nanos as f64 / self.gpu_frames as f64 / NANOS_PER_MILLI),
            sprites: self.sprites as f64 / frames,
            draw_calls: self.draw_calls as f64 / frames,
        }
    }
}

/// The figures of one size of horde, per frame unless said otherwise.
struct Figures {
    enemy_count: u32,
    frames_per_second: f64,
    frame_millis: f64,
    slow_frame_millis: f64,
    /// Per tick.
    tick_millis: f64,
    prepare_millis: f64,
    /// `None` on a GPU without timings.
    gpu_millis: Option<f64>,
    sprites: f64,
    draw_calls: f64,
}

impl Figures {
    fn gpu(&self) -> String {
        self.gpu_millis
            .map_or_else(|| "unavailable".to_owned(), |millis| format!("{millis:.3}"))
    }

    fn log(&self) {
        info!(
            "{} enemies: {:.0} FPS, frame {:.2} ms (99th percentile {:.2} ms), tick {:.2} ms, preparation {:.2} ms, GPU {} ms, {:.0} sprites in {:.1} draw calls",
            self.enemy_count,
            self.frames_per_second,
            self.frame_millis,
            self.slow_frame_millis,
            self.tick_millis,
            self.prepare_millis,
            self.gpu(),
            self.sprites,
            self.draw_calls,
        );
    }

    fn table_row(&self) -> String {
        format!(
            "| {} | {:.0} | {:.2} | {:.2} | {:.2} | {:.2} | {} | {:.1} |",
            self.enemy_count,
            self.frames_per_second,
            self.frame_millis,
            self.slow_frame_millis,
            self.tick_millis,
            self.prepare_millis,
            self.gpu(),
            self.draw_calls,
        )
    }
}

/// Moves the measurement series on by the previous frame's profile (presentation).
pub fn measure(
    profile: Res<LastFrameProfile>,
    time: Res<FrameTime>,
    mut series: ResMut<Series>,
    mut order: ResMut<HordeOrder>,
) {
    series.advance(profile.profile(), time.frame_secs(), &mut order);
}
