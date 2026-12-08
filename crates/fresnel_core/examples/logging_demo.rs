//! Logging demo: every level on the colored console and in a log file, a rate-limited message, and a worker
//! thread whose panic is written to the log while the demo keeps running.
//!
//! Run with `cargo run -p fresnel_core --example logging_demo`. Set `FRESNEL_LOG` (e.g. `warn`) to change the
//! filter.

use std::path::Path;
use std::thread;
use std::time::Duration;

use fresnel_core::log::{Filter, Level, LevelFilter, LogConfig};

/// Log file written by the demo, relative to the working directory.
const LOG_FILE: &str = "target/logging_demo.log";
/// Frames simulated to show rate limiting.
const FRAME_COUNT: u32 = 50;
/// Duration of one simulated frame.
const FRAME_DURATION: Duration = Duration::from_millis(20);
/// Minimum time between two reports of the repeated warning.
const REPORT_INTERVAL: Duration = Duration::from_millis(250);
/// Name of the worker thread that panics.
const PANICKING_WORKER: &str = "asset-worker";

fn main() -> Result<(), fresnel_core::Error> {
    fresnel_core::log::init(LogConfig {
        filter: Filter::from_env_or(Filter::new(LevelFilter::Trace))?,
        is_console_enabled: true,
        file: Some(LOG_FILE.into()),
    })?;

    fresnel_core::error!("something failed: cannot open `{}`", "hero.ron");
    fresnel_core::warn!("degraded: falling back to the default atlas");
    fresnel_core::info!("lifecycle: scene `{}` loaded", "forest");
    fresnel_core::debug!("development: {} entities spawned", 1_200);
    fresnel_core::trace!("development: visiting archetype {}", 4);

    for frame in 0..FRAME_COUNT {
        fresnel_core::log_every!(
            REPORT_INTERVAL,
            Level::Warn,
            "sprite missing at frame {frame}"
        );
        thread::sleep(FRAME_DURATION);
    }

    let worker = thread::Builder::new()
        .name(PANICKING_WORKER.to_owned())
        .spawn(|| panic!("simulated crash: atlas page {} missing", 3))
        .expect("the demo can spawn a thread");
    if worker.join().is_err() {
        fresnel_core::info!("`{PANICKING_WORKER}` crashed; its panic is in the log above");
    }

    fresnel_core::info!("log file written to `{}`", Path::new(LOG_FILE).display());
    Ok(())
}
