//! Loading in the background: a detached job per asset reads its file and decodes it, then sends it back.

use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::Sender;
use std::time::Instant;

use fresnel_core::profile_scope;
use fresnel_jobs::JobSystem;

use crate::{Asset, Error, VirtualFile};

/// An asset to load: its file, found when it was asked for.
#[derive(Debug)]
pub(crate) struct LoadRequest {
    /// Index of its handle.
    pub(crate) index: u32,
    /// Which load of the asset this is: 0 for the first, then one more for each reload. Only the result of the
    /// latest load counts, whatever order loads finish in.
    pub(crate) version: u32,
    pub(crate) file: VirtualFile,
}

impl LoadRequest {
    /// Whether it loads the asset again, after its file changed.
    pub(crate) fn is_reload(&self) -> bool {
        self.version > 0
    }
}

/// A load that has finished, sent back from the background.
pub(crate) struct Loaded<T: Asset> {
    pub(crate) request: LoadRequest,
    /// When it started, to measure how long it took.
    pub(crate) started_at: Instant,
    pub(crate) result: Result<T, LoadFailure<T::Error>>,
}

/// Why an asset could not be loaded.
#[derive(Debug)]
pub(crate) enum LoadFailure<E> {
    /// Its file could not be found or read.
    File(Error),
    /// Its file holds no valid asset.
    Decode(E),
    /// Its decoder panicked (the panic hook logged where).
    Panicked,
}

impl<E: fmt::Display> fmt::Display for LoadFailure<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(error) => write!(f, "{error}"),
            Self::Decode(error) => write!(f, "{error}"),
            Self::Panicked => write!(f, "its decoder panicked"),
        }
    }
}

/// Loads `request` in the background, on `jobs`, and sends the result to `finished`, with `started_at`, when
/// the load started.
pub(crate) fn spawn_load<T: Asset>(
    jobs: &JobSystem,
    request: LoadRequest,
    started_at: Instant,
    finished: Sender<Loaded<T>>,
) {
    jobs.spawn(move || {
        profile_scope!("assets.load");
        let result = load(&request.file);
        // Fails only once the `Assets` waiting for it is dropped: the asset is no longer wanted.
        let _ = finished.send(Loaded {
            request,
            started_at,
            result,
        });
    });
}

/// Reads `file` and decodes it.
fn load<T: Asset>(file: &VirtualFile) -> Result<T, LoadFailure<T::Error>> {
    let bytes = file.read().map_err(LoadFailure::File)?;
    match panic::catch_unwind(AssertUnwindSafe(|| T::decode(&bytes))) {
        Ok(decoded) => decoded.map_err(LoadFailure::Decode),
        Err(_) => Err(LoadFailure::Panicked),
    }
}
