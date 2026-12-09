//! What loading reports: a log line and counters per asset, and a summary per batch of loads.

use std::any;
use std::fmt::Display;
use std::time::{Duration, Instant};

use fresnel_core::profile_count;

use crate::VirtualPath;
use crate::load::LoadRequest;

/// Milliseconds in one second, for the logs.
const MILLIS_PER_SEC: f64 = 1e3;

/// The loads of one type that ran together: from the first started while none was running, to the update that
/// finds none left. Summed up in one log line, such as a level's textures.
#[derive(Debug, Default)]
pub(crate) struct LoadBatch {
    /// When the batch's first load started; `None` between batches.
    started_at: Option<Instant>,
    loaded: u32,
    failed: u32,
}

impl LoadBatch {
    /// Counts a load starting in the background now, at `started_at`.
    pub(crate) fn start(&mut self, started_at: Instant) {
        self.started_at.get_or_insert(started_at);
    }

    /// Logs and counts the asset `request` loaded, ready after loading since `started_at`: at the debug level,
    /// or at the info level if it was reloaded after its file changed.
    pub(crate) fn loaded(&mut self, request: &LoadRequest, started_at: Instant) {
        let (path, elapsed) = (request.file.path(), started_at.elapsed());
        if request.is_reload() {
            fresnel_core::info!("reloaded `{path}` in {:.1} ms", millis(elapsed));
        } else {
            fresnel_core::debug!("loaded `{path}` in {:.1} ms", millis(elapsed));
        }
        profile_count!("assets.loaded", 1);
        profile_count!(
            "assets.load_ns",
            u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX)
        );
        self.loaded += 1;
    }

    /// Reports the asset `request` loaded, which failed to load, or to reload, in the background because of
    /// `failure`.
    pub(crate) fn failed(&mut self, request: &LoadRequest, failure: &dyn Display) {
        let path = request.file.path();
        if request.is_reload() {
            report_reload_failure(path, failure);
        } else {
            report_failure(path, failure);
        }
        self.failed += 1;
    }

    /// Ends the batch, if one is running: logs how many assets of type `T` it loaded, how many failed, and how
    /// long it took.
    pub(crate) fn finish<T>(&mut self) {
        let Some(started_at) = self.started_at.take() else {
            return;
        };
        fresnel_core::info!(
            "`{}` assets: {} loaded, {} failed, in {:.1} ms",
            short_type_name::<T>(),
            self.loaded,
            self.failed,
            millis(started_at.elapsed())
        );
        (self.loaded, self.failed) = (0, 0);
    }
}

/// Logs and counts an asset that failed to load.
pub(crate) fn report_failure(path: &VirtualPath, failure: &dyn Display) {
    fresnel_core::error!("cannot load `{path}`: {failure}");
    profile_count!("assets.failed", 1);
}

/// Logs and counts an asset that failed to load again after its file changed: it stays as it was, the previous
/// version kept if it had one.
pub(crate) fn report_reload_failure(path: &VirtualPath, failure: &dyn Display) {
    fresnel_core::error!("cannot reload `{path}`: {failure}; it stays as it was");
    profile_count!("assets.failed", 1);
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * MILLIS_PER_SEC
}

/// The name of `T` without its module path: `Texture` for `fresnel_render::texture::Texture`.
pub(crate) fn short_type_name<T>() -> &'static str {
    let name = any::type_name::<T>();
    name.rsplit("::").next().unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Texture;

    #[test]
    fn type_names_lose_their_module_path() {
        assert_eq!(short_type_name::<Texture>(), "Texture");
        assert_eq!(short_type_name::<u32>(), "u32");
    }
}
