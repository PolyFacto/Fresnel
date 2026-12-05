//! Tests of the hot reload: the assets whose file changes are loaded again.
//!
//! They write the files, and wait for the watcher of the operating system to report the changes.

#![cfg(feature = "hot_reload")]

mod common;

use std::path::Path;
use std::str::Utf8Error;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use fresnel_assets::{Asset, AssetConfig, AssetLoader, Assets, Handle, Image, LoadState};
use fresnel_jobs::{JobConfig, JobSystem};
use tempfile::TempDir;

use common::encode_rgba;

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 128];
/// How long a test waits for a load or a reload before it fails.
const TIMEOUT: Duration = Duration::from_secs(10);
/// How long a test waits to check that nothing is loaded again: longer than the debounce.
const QUIET: Duration = Duration::from_secs(1);
/// How long a test sleeps between two calls to `update`.
const FRAME: Duration = Duration::from_millis(1);

/// The assets loaded from a folder, and the folder, removed when the test ends.
///
/// The assets come first, so that they stop watching the folder before it is removed.
struct Fixture {
    assets: Assets,
    folder: TempDir,
}

impl Fixture {
    /// Writes the files, then starts the assets, so that the watcher sees the first writes on no
    /// platform but macOS, whose watcher may report them: the tests wait for the content of the
    /// new version, not only for a reload.
    fn new(hot_reload: bool, files: &[(&str, &[u8])]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        for (path, bytes) in files {
            write(folder.path(), path, bytes);
        }
        let jobs = Arc::new(JobSystem::new(JobConfig { worker_count: 1 }).unwrap());
        let config = AssetConfig {
            hot_reload,
            ..AssetConfig::new(folder.path())
        };
        let assets = Assets::new(jobs, config).unwrap();
        Self { assets, folder }
    }

    fn write(&self, path: &str, bytes: &[u8]) {
        write(self.folder.path(), path, bytes);
    }

    /// Calls `update` until the asset of `handle` is no longer loading, and returns its state.
    fn wait<T: Asset>(&mut self, handle: Handle<T>) -> LoadState {
        self.update_until(|assets| assets.state(handle) != LoadState::Loading);
        self.assets.state(handle)
    }

    /// Calls `update` until `done` returns `true`, and fails the test after the timeout.
    fn update_until(&mut self, mut done: impl FnMut(&Assets) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            self.assets.update();
            if done(&self.assets) {
                return;
            }
            assert!(Instant::now() < deadline, "timed out");
            thread::sleep(FRAME);
        }
    }

    /// Calls `update` until the image of `handle` is listed as loaded again with `pixels`.
    fn wait_for_reload(&mut self, handle: Handle<Image>, pixels: &[u8]) {
        self.update_until(|assets| {
            assets
                .reloaded::<Image>()
                .any(|reloaded| reloaded == handle)
                && assets.get(handle).unwrap().pixels() == pixels
        });
    }
}

/// Writes a file whole, as editors save: into a temporary file, then renamed onto the file, so
/// that the watcher never sees it half written.
fn write(folder: &Path, path: &str, bytes: &[u8]) {
    let path = folder.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, bytes).unwrap();
    std::fs::rename(temporary, path).unwrap();
}

/// A text asset, whose loader records every file it reads.
#[derive(Debug, PartialEq)]
struct Text(String);
impl Asset for Text {}

#[derive(Clone, Default)]
struct TextLoader {
    reads: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl TextLoader {
    fn has_read(&self, bytes: &[u8]) -> bool {
        self.reads.lock().unwrap().iter().any(|read| read == bytes)
    }
}

impl AssetLoader for TextLoader {
    type Asset = Text;
    type Error = Utf8Error;

    fn extensions(&self) -> &[&str] {
        &["txt"]
    }

    fn load(&self, bytes: &[u8]) -> Result<Text, Utf8Error> {
        self.reads.lock().unwrap().push(bytes.to_vec());
        Ok(Text(std::str::from_utf8(bytes)?.to_owned()))
    }
}

/// The bytes of a file, as a second type of asset read from the same PNG files.
struct Raw;
impl Asset for Raw {}

struct RawLoader;

impl AssetLoader for RawLoader {
    type Asset = Raw;
    type Error = Utf8Error;

    fn extensions(&self) -> &[&str] {
        &["png"]
    }

    fn load(&self, _bytes: &[u8]) -> Result<Raw, Utf8Error> {
        Ok(Raw)
    }
}

#[test]
fn a_changed_file_is_loaded_again() {
    let red = encode_rgba(1, 1, &RED);
    let mut fixture = Fixture::new(true, &[("sprites/hero.png", &red)]);
    assert!(fixture.assets.hot_reload());

    let hero = fixture.assets.load::<Image>("sprites/hero.png");
    assert_eq!(fixture.wait(hero), LoadState::Loaded);
    assert_eq!(fixture.assets.reloaded::<Image>().count(), 0);

    fixture.write("sprites/hero.png", &encode_rgba(1, 1, &BLUE));
    fixture.wait_for_reload(hero, &BLUE);
    assert_eq!(fixture.assets.state(hero), LoadState::Loaded);

    // The reload is listed by the `update` that stored it only.
    fixture.assets.update();
    assert_eq!(fixture.assets.reloaded::<Image>().count(), 0);
}

#[test]
fn a_file_that_fails_to_load_keeps_the_previous_version() {
    const INVALID_UTF8: &[u8] = &[0xFF];
    let mut fixture = Fixture::new(true, &[("intro.txt", b"first")]);
    let loader = TextLoader::default();
    fixture.assets.register_loader(loader.clone());

    let intro = fixture.assets.load::<Text>("intro.txt");
    assert_eq!(fixture.wait(intro), LoadState::Loaded);

    fixture.write("intro.txt", INVALID_UTF8);
    fixture.update_until(|_| loader.has_read(INVALID_UTF8));

    // Its result is stored before that of the next change, which waits for it.
    fixture.write("intro.txt", b"third");
    fixture.update_until(|assets| {
        assert_eq!(assets.state(intro), LoadState::Loaded);
        let reloaded = assets.reloaded::<Text>().any(|reloaded| reloaded == intro);
        let text = assets.get(intro).unwrap();
        assert_eq!(*text == Text("third".to_owned()), reloaded);
        assert!(reloaded || *text == Text("first".to_owned()));
        reloaded
    });
}

#[test]
fn a_failed_asset_loads_once_its_file_is_fixed() {
    let mut broken = encode_rgba(1, 1, &RED);
    broken.truncate(broken.len() / 2);
    let mut fixture = Fixture::new(true, &[("hero.png", &broken)]);

    let hero = fixture.assets.load::<Image>("hero.png");
    let missing = fixture.assets.load::<Image>("missing.png");
    assert_eq!(fixture.wait(hero), LoadState::Failed);
    assert_eq!(fixture.wait(missing), LoadState::Failed);

    fixture.write("hero.png", &encode_rgba(1, 1, &RED));
    fixture.wait_for_reload(hero, &RED);
    assert!(fixture.assets.error(hero).is_none());

    fixture.write("missing.png", &encode_rgba(1, 1, &BLUE));
    fixture.wait_for_reload(missing, &BLUE);
}

#[test]
fn reloads_are_listed_by_type() {
    let red = encode_rgba(1, 1, &RED);
    let mut fixture = Fixture::new(true, &[("hero.png", &red)]);
    fixture.assets.register_loader(RawLoader);

    let image = fixture.assets.load::<Image>("hero.png");
    let raw = fixture.assets.load::<Raw>("hero.png");
    assert_eq!(fixture.wait(image), LoadState::Loaded);
    assert_eq!(fixture.wait(raw), LoadState::Loaded);

    fixture.write("hero.png", &encode_rgba(1, 1, &BLUE));
    let mut images = Vec::new();
    let mut raws = Vec::new();
    fixture.update_until(|assets| {
        images.extend(assets.reloaded::<Image>());
        raws.extend(assets.reloaded::<Raw>());
        !images.is_empty() && !raws.is_empty()
    });
    assert_eq!(images, [image]);
    assert_eq!(raws, [raw]);
}

#[test]
fn the_hot_reload_can_be_turned_off() {
    let red = encode_rgba(1, 1, &RED);
    let mut fixture = Fixture::new(false, &[("hero.png", &red)]);
    assert!(!fixture.assets.hot_reload());

    let hero = fixture.assets.load::<Image>("hero.png");
    assert_eq!(fixture.wait(hero), LoadState::Loaded);

    fixture.write("hero.png", &encode_rgba(1, 1, &BLUE));
    let deadline = Instant::now() + QUIET;
    while Instant::now() < deadline {
        fixture.assets.update();
        assert_eq!(fixture.assets.reloaded::<Image>().count(), 0);
        thread::sleep(FRAME);
    }
    assert_eq!(fixture.assets.get(hero).unwrap().pixels(), RED);
}

#[test]
fn a_missing_root_folder_turns_the_hot_reload_off() {
    let folder = tempfile::tempdir().unwrap();
    let jobs = Arc::new(JobSystem::new(JobConfig { worker_count: 1 }).unwrap());
    let config = AssetConfig::new(folder.path().join("missing"));

    let assets = Assets::new(jobs, config).unwrap();
    assert!(!assets.hot_reload());
}
