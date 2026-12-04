//! Writes a few logs, then panics, to check the log file and the crash report by hand.
//!
//! Run it with `cargo run -p fresnel_log --example crash`, as described in
//! `docs/engine/procedures/log.md`. The files are written to the `fresnel_log_example` folder of
//! the temporary folder of the system.

use std::env;

const TICK_COUNT: u32 = 3;

fn main() {
    let directory = env::temp_dir().join("fresnel_log_example");
    let config = fresnel_log::Config::new(&directory, "example", "0.1.0");
    fresnel_log::init(config).expect("the logs should start");
    fresnel_log::info!("logs written to {}", directory.display());

    for tick in 0..TICK_COUNT {
        fresnel_log::debug!("tick {tick}");
    }
    fresnel_log::warn!("about to crash");
    panic!("the example crashed on purpose");
}
