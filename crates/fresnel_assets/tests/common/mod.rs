//! Helpers shared by the tests: PNG files and waiting for loads.

#![allow(
    dead_code,
    reason = "each test file uses part of the helpers: `expect` would go unfulfilled in some"
)]

use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use fresnel_assets::{Asset, AssetConfig, Assets, Handle, LoadState};
use fresnel_jobs::{JobConfig, JobSystem};
use png::{BitDepth, ColorType};
use tempfile::TempDir;

/// How long a test waits for a load before it fails.
const LOAD_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a test sleeps between two calls to `update`.
const FRAME: Duration = Duration::from_millis(1);

/// Encodes a PNG image.
pub fn encode_png(
    width: u32,
    height: u32,
    color: ColorType,
    depth: BitDepth,
    configure: impl FnOnce(&mut png::Encoder<'_, &mut Vec<u8>>),
    data: &[u8],
) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        encoder.set_depth(depth);
        configure(&mut encoder);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(data).unwrap();
    }
    bytes
}

/// Encodes an 8-bit RGBA PNG image.
pub fn encode_rgba(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    encode_png(
        width,
        height,
        ColorType::Rgba,
        BitDepth::Eight,
        |_| {},
        pixels,
    )
}

/// A folder of assets, removed when the test ends, and the assets loaded from it.
pub struct Fixture {
    pub folder: TempDir,
    pub assets: Assets,
}

impl Fixture {
    pub fn new(worker_count: usize) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let jobs = Arc::new(JobSystem::new(JobConfig { worker_count }).unwrap());
        let assets = Assets::new(jobs, AssetConfig::new(folder.path())).unwrap();
        Self { folder, assets }
    }

    pub fn write(&self, path: impl AsRef<Path>, bytes: &[u8]) {
        let path = self.folder.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// Calls `update` until the asset of `handle` is no longer loading, and returns its state.
    pub fn wait<T: Asset>(&mut self, handle: Handle<T>) -> LoadState {
        let deadline = Instant::now() + LOAD_TIMEOUT;
        loop {
            self.assets.update();
            let state = self.assets.state(handle);
            if state != LoadState::Loading {
                return state;
            }
            assert!(Instant::now() < deadline, "the asset is still loading");
            thread::sleep(FRAME);
        }
    }
}
