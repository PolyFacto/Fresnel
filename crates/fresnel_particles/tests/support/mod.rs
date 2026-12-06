//! What the tests of the particles share: assets to make the handles of their images.

use std::sync::Arc;

use fresnel_assets::{AssetConfig, Assets, Handle, Image};
use fresnel_jobs::{JobConfig, JobSystem};
use tempfile::TempDir;

/// Assets read from a temporary folder, deleted with them. The images of the tests are never
/// drawn, so their files need not exist: only their handles and paths matter.
pub struct TestAssets {
    pub assets: Assets,
    _folder: TempDir,
}

impl TestAssets {
    pub fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let jobs = Arc::new(JobSystem::new(JobConfig { worker_count: 0 }).unwrap());
        let assets = Assets::new(jobs, AssetConfig::new(folder.path())).unwrap();
        Self {
            assets,
            _folder: folder,
        }
    }

    /// The handle of the image `name`.
    pub fn image(&mut self, name: &str) -> Handle<Image> {
        self.assets.load::<Image>(name)
    }
}
