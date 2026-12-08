//! Window demo: an empty window driven by the engine's main loop, logging once per second how many frames and
//! simulation ticks ran, and what the presentation knows of the window.
//!
//! Run with `cargo run -p fresnel_platform --example window`, and add `--features profiling` to check that the
//! profiled build runs too. Set `FRESNEL_LOG=debug` to also see each resize.
//!
//! Try: resizing the window, moving it to a monitor of another scale factor, Alt+Enter (borderless fullscreen
//! and back), minimizing it (the ticks keep counting, the window is reported hidden), closing it. Ticks stay at
//! 60 per second whatever the frame rate; the window draws nothing yet (the GPU surface comes next).

use std::error::Error;

use fresnel_app::{App, AppSettings, FrameTime};
use fresnel_core::info;
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_ecs::{Res, ResMut, Resource};
use fresnel_jobs::JobSystem;
use fresnel_platform::{WindowSettings, WindowState};

/// Seed of the app; nothing in the demo is random.
const SEED: u64 = 0;
/// Seconds of real time between two reports.
const REPORT_INTERVAL_SECS: f32 = 1.0;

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
    let (schedule, world) = app.simulation_mut();
    let stage = schedule.add_stage("demo.simulation");
    schedule.add_system(world, stage, "demo.count_tick", count_tick);
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage("demo.presentation");
    schedule.add_system(world, stage, "demo.report", report);

    fresnel_platform::run(&mut app, &jobs, WindowSettings::new("Fresnel window demo"))?;
    info!("demo ended after {} ticks", app.next_tick());
    Ok(())
}
