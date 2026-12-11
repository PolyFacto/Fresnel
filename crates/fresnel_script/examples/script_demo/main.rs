//! Script demo: Luau scripts from the content, run at each tick, in the console.
//!
//! Run with `cargo run -p fresnel_script --example script_demo --release --features dev,profiling`; stop it with
//! Ctrl+C.
//!
//! The demo copies its scripts (`examples/script_demo/content`) to `target/script_demo/content`, where they can be
//! edited while it runs, then runs three of them at 60 ticks per second:
//!
//! - `counter.luau` prints the seconds since it started, through a module, `format.luau`; saving either reloads it,
//!   its count kept;
//! - `broken.luau` fails after two seconds: the error names its line, and it stops;
//! - `endless.luau` enters an endless loop after three seconds: it is stopped, and the game runs on.
//!
//! With the `profiling` feature, the cost of a call into a script is printed every five seconds.

use std::fs;
use std::io;
use std::num::NonZeroUsize;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use fresnel_app::{App, AppSettings};
use fresnel_assets::{ContentWatcher, VirtualFileSystem, VirtualPath, watch_content};
use fresnel_core::log::{Filter, LevelFilter, LogConfig};
use fresnel_jobs::JobSystem;

/// Seed of the demo's game: `math.random` draws the same numbers at each run.
const SEED: u64 = 2026;
/// Where the demo's scripts are, in the crate.
const SOURCE_CONTENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/script_demo/content");
/// Where the demo copies its scripts, from the working directory, to be edited while it runs.
const EDITED_CONTENT: &str = "target/script_demo/content";
/// The scripts the demo runs.
const SCRIPTS: [&str; 3] = [
    "scripts/counter.luau",
    "scripts/broken.luau",
    "scripts/endless.luau",
];
/// Name of the presentation stage watching the content, and of its system.
const HOT_RELOAD: &str = "demo.hot_reload";
/// Duration of a displayed frame: a 60 Hz display.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// Workers of the job system: loads run in the background.
const WORKERS: NonZeroUsize = NonZeroUsize::new(2).expect("two is not zero");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Info))?,
        is_console_enabled: true,
        ..LogConfig::default()
    })?;
    copy_directory(Path::new(SOURCE_CONTENT), Path::new(EDITED_CONTENT))?;
    let mut content = VirtualFileSystem::new();
    content.mount_directory("demo", EDITED_CONTENT)?;
    fresnel_core::info!(
        "edit the scripts in `{}` while the demo runs; Ctrl+C stops it",
        std::path::absolute(EDITED_CONTENT)?.display()
    );

    let mut app = App::new(AppSettings::new(SEED));
    app.world_mut().insert_resource(content);
    app.world_mut().insert_resource(ContentWatcher::new());
    let (schedule, world) = app.presentation_mut();
    let stage = schedule.add_stage(HOT_RELOAD);
    schedule.add_system(world, stage, HOT_RELOAD, watch_content);
    for script in SCRIPTS {
        fresnel_script::add_script(&mut app, &VirtualPath::new(script)?)?;
    }

    let jobs = JobSystem::with_worker_count(WORKERS)?;
    let mut report = report::CallReport::new();
    let mut previous = Instant::now();
    loop {
        let now = Instant::now();
        app.frame(now - previous, &jobs)?;
        previous = now;
        report.frame();
        thread::sleep(FRAME.saturating_sub(now.elapsed()));
    }
}

/// Copies the files of `from` into `to`, created if needed, directories included; files already in `to` are
/// replaced, so that each run starts from the demo's scripts.
fn copy_directory(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_directory(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The cost of a call into a script, printed every few seconds with the `profiling` feature.
#[cfg(feature = "profiling")]
mod report {
    use std::time::{Duration, Instant};

    use fresnel_core::profile::{FrameProfile, collect_frame};

    /// How often the cost of a call is printed.
    const INTERVAL: Duration = Duration::from_secs(5);
    /// Bytes in a kibibyte, for the report.
    const BYTES_PER_KIB: u64 = 1024;
    /// Nanoseconds in a microsecond, for the report.
    const NANOS_PER_MICRO: f64 = 1e3;

    pub(crate) struct CallReport {
        frame: FrameProfile,
        started: Instant,
        nanos: u64,
        calls: u64,
    }

    impl CallReport {
        pub(crate) fn new() -> Self {
            Self {
                frame: FrameProfile::new(),
                started: Instant::now(),
                nanos: 0,
                calls: 0,
            }
        }

        /// Adds the calls of the frame that just ran, and prints their mean cost once [`INTERVAL`] has passed.
        pub(crate) fn frame(&mut self) {
            collect_frame(&mut self.frame);
            self.nanos += self.frame.zone_nanos("script.call");
            self.calls += self.frame.counter("script.calls").unwrap_or_default();
            if self.started.elapsed() < INTERVAL || self.calls == 0 {
                return;
            }
            fresnel_core::info!(
                "{} calls into scripts in {} s, {:.2} µs each on average, scripts using {} KiB",
                self.calls,
                INTERVAL.as_secs(),
                self.nanos as f64 / self.calls as f64 / NANOS_PER_MICRO,
                self.frame
                    .counter("script.memory_bytes")
                    .unwrap_or_default()
                    / BYTES_PER_KIB
            );
            self.started = Instant::now();
            (self.nanos, self.calls) = (0, 0);
        }
    }
}

/// Without the `profiling` feature, nothing is measured.
#[cfg(not(feature = "profiling"))]
mod report {
    pub(crate) struct CallReport;

    impl CallReport {
        pub(crate) fn new() -> Self {
            Self
        }

        pub(crate) fn frame(&mut self) {}
    }
}
