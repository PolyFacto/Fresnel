//! Window demo: a window driven by the engine's main loop and cleared by the GPU every frame to a slowly
//! changing color, logging once per second how many frames and simulation ticks ran, and what the presentation
//! knows of the window.
//!
//! Every few seconds the demo switches to the next frame pacing of [`PACINGS`] (VSync on or off, with or
//! without a frame rate limit) and logs it: the frames per second reported must follow (the display's refresh
//! rate with VSync, the limit when there is one, as fast as the GPU goes otherwise).
//!
//! Run with `cargo run -p fresnel_platform --example window`, and add `--features profiling` to check that the
//! profiled build runs too. Set `FRESNEL_LOG=debug` to also see each resize and the GPUs considered, and
//! `FRESNEL_GPU_BACKEND=vulkan` or `dx12` to render through one graphics API.
//!
//! Try: resizing the window, moving it to a monitor of another scale factor, Alt+Enter (borderless fullscreen
//! and back), minimizing it (the ticks keep counting, the window is reported hidden), closing it. Ticks stay at
//! 60 per second whatever the frame rate.

use std::error::Error;
use std::f32::consts::TAU;
use std::num::NonZeroU32;

use fresnel_app::{App, AppSettings, FrameTime};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_jobs::JobSystem;
use fresnel_platform::{FramePacing, WindowSettings, WindowState};
use fresnel_render::{ClearColor, Color};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;
/// Seconds of real time between two reports.
const REPORT_INTERVAL_SECS: f32 = 1.0;
/// Seconds of real time spent in each frame pacing of [`PACINGS`].
const PACING_INTERVAL_SECS: f32 = 5.0;
/// Seconds for the clear color to go round the color wheel.
const COLOR_CYCLE_SECS: f32 = 12.0;
/// Brightness of the clear color, linear: dim enough to look at for a while.
const COLOR_BRIGHTNESS: f32 = 0.25;

/// The frame pacings the demo goes through, in turn.
const PACINGS: [FramePacing; 4] = [
    FramePacing {
        is_vsync_enabled: true,
        max_frame_rate: None,
    },
    FramePacing {
        is_vsync_enabled: false,
        max_frame_rate: None,
    },
    FramePacing {
        is_vsync_enabled: false,
        max_frame_rate: Some(NonZeroU32::new(144).expect("not zero")),
    },
    FramePacing {
        is_vsync_enabled: true,
        max_frame_rate: Some(NonZeroU32::new(30).expect("not zero")),
    },
];

/// Simulation ticks run since the start.
#[derive(Default)]
struct TickCount(u64);
impl Resource for TickCount {}

/// Frames run since the start and since the last report.
#[derive(Default)]
struct FrameReport {
    total_frames: u64,
    frames_since_report: u32,
    secs_since_report: f32,
}
impl Resource for FrameReport {}

/// Seconds of real time since the start, and since the last change of frame pacing.
#[derive(Default)]
struct DemoClock {
    secs: f32,
    secs_since_pacing: f32,
    pacing: usize,
}
impl Resource for DemoClock {}

fn count_tick(mut ticks: ResMut<TickCount>) {
    ticks.0 += 1;
}

fn report(
    time: Res<FrameTime>,
    ticks: Res<TickCount>,
    window: Res<WindowState>,
    mut report: ResMut<FrameReport>,
) {
    report.total_frames += 1;
    report.frames_since_report += 1;
    report.secs_since_report += time.frame_secs();
    if report.secs_since_report < REPORT_INTERVAL_SECS {
        return;
    }
    info!(
        "{} frames ({:.0} per second), {} ticks; window {}×{} px, scale factor {}, {:?}, {}",
        report.total_frames,
        report.frames_since_report as f32 / report.secs_since_report,
        ticks.0,
        window.width(),
        window.height(),
        window.scale_factor(),
        window.mode(),
        if window.is_visible() {
            "visible"
        } else {
            "hidden"
        },
    );
    report.frames_since_report = 0;
    report.secs_since_report = 0.0;
}

/// Turns the clear color round the color wheel, and switches to the next frame pacing when its time is up.
fn animate(
    time: Res<FrameTime>,
    mut clock: ResMut<DemoClock>,
    mut color: ResMut<ClearColor>,
    mut pacing: ResMut<FramePacing>,
) {
    clock.secs += time.frame_secs();
    clock.secs_since_pacing += time.frame_secs();
    let angle = clock.secs / COLOR_CYCLE_SECS * TAU;
    // Three waves a third of a turn apart: a hue going round the wheel.
    let channel = |offset: f32| COLOR_BRIGHTNESS * (0.5 + 0.5 * (angle + offset * TAU).cos());
    *color = ClearColor(Color::new(
        channel(0.0),
        channel(1.0 / 3.0),
        channel(2.0 / 3.0),
    ));
    if clock.secs_since_pacing >= PACING_INTERVAL_SECS {
        clock.secs_since_pacing = 0.0;
        clock.pacing = (clock.pacing + 1) % PACINGS.len();
        *pacing = PACINGS[clock.pacing];
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        file: None,
    })?;
    let jobs = JobSystem::new()?;
    let mut app = App::new(AppSettings::new(SEED));
    app.world_mut().insert_resource(TickCount::default());
    app.world_mut().insert_resource(FrameReport::default());
    app.world_mut().insert_resource(DemoClock::default());
    app.world_mut().insert_resource(ClearColor::default());
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.simulation");
    schedule.add_system(world, stage, "demo.count_tick", count_tick);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.report", report);
    schedule.add_system(world, stage, "demo.animate", animate);

    let settings = WindowSettings {
        pacing: PACINGS[0],
        ..WindowSettings::new("Fresnel window demo")
    };
    fresnel_platform::run(&mut app, &jobs, settings)?;
    info!("demo ended after {} ticks", app.next_tick());
    Ok(())
}
