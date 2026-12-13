//! `ltc-fit`: the tables through which area lights light polished surfaces (ADR 0079), linearly transformed cosines
//! fitted to the engine's own BRDF, written as `fresnel_render` embeds them.
//!
//! Fitting takes a minute of one core, spread over the job system: too long for every start or build, so the tables
//! are committed in `crates/fresnel_render/src/ltc/`, and fitted again whenever the lighting's BRDF changes (its
//! tests say when: `accuracy.rs`).

#[cfg(test)]
mod accuracy;
mod brdf;
mod fit;
mod half;
mod table;

use std::fs;
use std::path::Path;
use std::time::Instant;

use fresnel_jobs::JobSystem;

use crate::error::Error;

/// Fits the tables and writes them into `directory`.
pub(crate) fn run(directory: &Path) -> Result<(), Error> {
    fs::create_dir_all(directory).map_err(|source| Error::CreateOutput {
        path: directory.to_owned(),
        source,
    })?;
    let jobs = JobSystem::new().map_err(Error::Jobs)?;
    let started = Instant::now();
    let table = fit::fit(&jobs);
    fresnel_core::info!(
        "{0}×{0} cells fitted in {1:.1} s on {2} workers",
        table::TABLE_SIZE,
        started.elapsed().as_secs_f64(),
        jobs.worker_count()
    );
    table.write(directory)?;
    fresnel_core::info!(
        "tables written into `{}`: `{}` and `{}`",
        directory.display(),
        table::MATRIX_FILE,
        table::AMPLITUDE_FILE
    );
    Ok(())
}
