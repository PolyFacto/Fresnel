//! Fresnel's command-line tools: Blender models rendered into enriched sprites, their collision and shadow mesh
//! exported beside them, then packed into atlases (docs/asset-pipeline.md).
//!
//! ```text
//! fresnel_tools render <model.blend> --output <directory> [--project <project.ron>] [--surfaces <surfaces.ron>]
//!                      [--blender <executable>]
//! fresnel_tools pack <rendered directory> --output <directory> [--project <project.ron>]
//! fresnel_tools test-model <model.blend> [--blender <executable>]
//! fresnel_tools test-scene <directory> [--blender <executable>]
//! fresnel_tools test-kit <directory> [--blender <executable>]
//! fresnel_tools light-reference <captures directory> --models <directory> [--blender <executable>]
//! fresnel_tools steadiness <frames directory> [--pan-px <pixels>] [--region <x>,<y>,<width>,<height>]
//!                          [--heatmap <file.png>]
//! fresnel_tools ltc-fit <directory>
//! ```
//!
//! Blender does the rendering, in the background, through the Python scripts of `blender/`, embedded in the tool.
//! `steadiness` measures runs of frames captured from the demos (docs/architecture/rendering.md#steadiness).
//! `ltc-fit` computes the area lights' tables for `fresnel_render` (ADR 0079).

#![forbid(unsafe_code)]

mod blender;
mod cli;
mod collision;
mod compress;
mod error;
mod exported;
mod frame;
mod game;
mod image;
mod light_reference;
mod ltc;
mod mipmap;
mod pack;
mod render;
mod shadow;
mod sprite;
mod steadiness;
#[cfg(test)]
mod test_support;
mod triangles;

use std::ffi::OsString;
use std::process::ExitCode;

use fresnel_core::log::{Filter, LogConfig};

use crate::blender::Blender;
use crate::cli::Command;
use crate::error::Error;

fn main() -> ExitCode {
    init_log();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            fresnel_core::error!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Logs to the console, at the level `FRESNEL_LOG` asks for (`debug` shows everything Blender prints).
fn init_log() {
    let filter = Filter::from_env_or(Filter::default());
    fresnel_core::log::init(LogConfig {
        filter: filter.as_ref().cloned().unwrap_or_default(),
        is_console_enabled: true,
        file: None,
    })
    .expect("the console cannot fail to open: only a log file can");
    if let Err(error) = filter {
        fresnel_core::warn!("{error}: logging at the default level");
    }
}

fn run() -> Result<(), Error> {
    match cli::parse(std::env::args_os().skip(1))? {
        Command::Render(request) => render::run(&request),
        Command::Pack(request) => pack::run(&request),
        Command::BuildTest {
            script,
            output,
            blender,
        } => Blender::locate(blender).run(script, None, &[OsString::from(&output)]),
        Command::LightReference(request) => light_reference::run(&request),
        Command::Steadiness(request) => steadiness::run(&request),
        Command::LtcFit(directory) => ltc::run(&directory),
        Command::Help => {
            fresnel_core::info!("{}", cli::USAGE);
            Ok(())
        }
    }
}
