//! Hot reload (`dev` feature): scanning the layers again after files changed, and reloading the assets of the files
//! that changed.

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use fresnel_assets::{Assets, ContentWatcher, LoadState, VirtualFileSystem};
use fresnel_jobs::JobSystem;

use crate::common::{Content, Number, PANIC, mount, path, pool, settle};

/// How long the test of the real watcher waits for the system to report a change, at most.
const WATCH_TIMEOUT: Duration = Duration::from_secs(10);
/// Pause between two frames of that test.
const FRAME_INTERVAL: Duration = Duration::from_millis(10);

/// Updates `assets` as frames would, until no load is pending.
fn finish_loads(assets: &mut Assets<Number>, files: &VirtualFileSystem, jobs: &JobSystem) {
    loop {
        assets.update(files, jobs);
        if assets.pending() == 0 {
            return;
        }
        thread::yield_now();
    }
}

/// Scans `files` again after the files at `touched` of `content` changed; returns the virtual paths that changed.
fn refresh(files: &mut VirtualFileSystem, content: &Content, touched: &[&str]) -> Vec<String> {
    let touched: Vec<PathBuf> = touched.iter().map(|path| content.root.join(path)).collect();
    files
        .refresh(&touched)
        .expect("test content can be scanned again")
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn a_changed_file_reloads_its_asset_under_the_same_handle() {
    let content = Content::new("reload_changed", "base");
    content.file("one.txt", "1").file("two.txt", "2");
    let mut files = mount(&[&content]);
    let jobs = pool(2);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("one.txt"));
    let two = assets.load(&files, &path("two.txt"));
    settle(&mut assets, &files, &jobs, one);
    settle(&mut assets, &files, &jobs, two);

    content.file("one.txt", "11");
    assert_eq!(refresh(&mut files, &content, &["one.txt"]), ["one.txt"]);
    assets.update(&files, &jobs);
    assert_eq!(assets.state(one), Some(LoadState::Ready), "while reloading");
    assert_eq!(assets.get(one), Some(&Number(1)), "the previous version");
    finish_loads(&mut assets, &files, &jobs);
    assert_eq!(assets.get(one), Some(&Number(11)));
    assert_eq!(assets.get(two), Some(&Number(2)), "untouched");
    assert_eq!(assets.reloaded(), [one]);
    assert_eq!(assets.load(&files, &path("one.txt")), one);
}

#[test]
fn a_failed_reload_keeps_the_previous_version() {
    let content = Content::new("reload_failed", "base");
    content.file("one.txt", "1").file("two.txt", "2");
    let mut files = mount(&[&content]);
    let jobs = pool(2);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("one.txt"));
    let two = assets.load(&files, &path("two.txt"));
    settle(&mut assets, &files, &jobs, one);
    settle(&mut assets, &files, &jobs, two);

    content.file("one.txt", "one").file("two.txt", PANIC);
    refresh(&mut files, &content, &["one.txt", "two.txt"]);
    finish_loads(&mut assets, &files, &jobs);
    assert_eq!(assets.state(one), Some(LoadState::Ready));
    assert_eq!(assets.get(one), Some(&Number(1)), "invalid content");
    assert_eq!(assets.get(two), Some(&Number(2)), "a panicking decoder");
    assert!(assets.reloaded().is_empty());
}

#[test]
fn a_deleted_file_keeps_the_previous_version() {
    let content = Content::new("reload_deleted", "base");
    content.file("one.txt", "1");
    let mut files = mount(&[&content]);
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("one.txt"));
    settle(&mut assets, &files, &jobs, one);

    fs::remove_file(content.root.join("one.txt")).expect("the test file can be deleted");
    assert_eq!(refresh(&mut files, &content, &["one.txt"]), ["one.txt"]);
    assert!(!files.exists(&path("one.txt")));
    finish_loads(&mut assets, &files, &jobs);
    assert_eq!(assets.get(one), Some(&Number(1)));
}

#[test]
fn a_failed_asset_loads_once_its_file_is_fixed() {
    let content = Content::new("reload_fixed", "base");
    content.file("invalid.txt", "three");
    let mut files = mount(&[&content]);
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let invalid = assets.load(&files, &path("invalid.txt"));
    assert_eq!(
        settle(&mut assets, &files, &jobs, invalid),
        LoadState::Failed
    );

    content.file("invalid.txt", "3");
    refresh(&mut files, &content, &["invalid.txt"]);
    finish_loads(&mut assets, &files, &jobs);
    assert_eq!(assets.get(invalid), Some(&Number(3)));
    assert_eq!(assets.reloaded(), [invalid]);
}

/// The system may report a new directory without the files written into it at once: scanning again finds them.
#[test]
fn an_asset_whose_file_appears_loads() {
    let content = Content::new("reload_appears", "base");
    let mut files = mount(&[&content]);
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let three = assets.load(&files, &path("numbers/three.txt"));
    assert_eq!(assets.state(three), Some(LoadState::Failed));

    content.file("numbers/three.txt", "3");
    assert_eq!(
        refresh(&mut files, &content, &["numbers"]),
        ["numbers/three.txt"]
    );
    finish_loads(&mut assets, &files, &jobs);
    assert_eq!(assets.get(three), Some(&Number(3)));
}

#[test]
fn a_file_overridden_by_a_higher_layer_changes_nothing_until_revealed() {
    let base = Content::new("reload_override", "base");
    let overriding = Content::new("reload_override", "mod");
    base.file("hero.txt", "1");
    overriding.file("hero.txt", "2");
    let mut files = mount(&[&base, &overriding]);
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let hero = assets.load(&files, &path("hero.txt"));
    settle(&mut assets, &files, &jobs, hero);

    base.file("hero.txt", "5");
    assert!(refresh(&mut files, &base, &["hero.txt"]).is_empty());
    assets.update(&files, &jobs);
    assert_eq!(assets.pending(), 0, "nothing to reload");

    fs::remove_file(overriding.root.join("hero.txt")).expect("the test file can be deleted");
    assert_eq!(
        refresh(&mut files, &overriding, &["hero.txt"]),
        ["hero.txt"]
    );
    finish_loads(&mut assets, &files, &jobs);
    assert_eq!(
        assets.get(hero),
        Some(&Number(5)),
        "read from the base layer"
    );
}

#[test]
fn the_latest_of_overlapping_reloads_wins() {
    let content = Content::new("reload_overlapping", "base");
    content.file("one.txt", "1");
    let mut files = mount(&[&content]);
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("one.txt"));
    settle(&mut assets, &files, &jobs, one);

    for value in ["2", "3", "4"] {
        content.file("one.txt", value);
        refresh(&mut files, &content, &["one.txt"]);
        assets.update(&files, &jobs);
    }
    finish_loads(&mut assets, &files, &jobs);
    assert_eq!(assets.get(one), Some(&Number(4)));
}

#[test]
fn assets_reload_every_change_since_their_last_update() {
    let content = Content::new("reload_missed", "base");
    content.file("one.txt", "1").file("two.txt", "2");
    let mut files = mount(&[&content]);
    let jobs = pool(2);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("one.txt"));
    let two = assets.load(&files, &path("two.txt"));
    settle(&mut assets, &files, &jobs, one);
    settle(&mut assets, &files, &jobs, two);

    content.file("one.txt", "11");
    refresh(&mut files, &content, &["one.txt"]);
    content.file("two.txt", "22");
    refresh(&mut files, &content, &["two.txt"]);
    finish_loads(&mut assets, &files, &jobs);
    assert_eq!(assets.get(one), Some(&Number(11)));
    assert_eq!(assets.get(two), Some(&Number(22)));
}

/// The real watcher, on the system's notifications: bounded by [`WATCH_TIMEOUT`], since the system reports
/// changes when it does.
#[test]
fn a_watched_file_overwritten_reloads() {
    let content = Content::new("reload_watched", "base");
    content.file("one.txt", "1");
    let mut files = mount(&[&content]);
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("one.txt"));
    settle(&mut assets, &files, &jobs, one);
    let mut watcher = ContentWatcher::new();
    watcher.update(&mut files);

    content.file("one.txt", "7");
    let start = Instant::now();
    while assets.get(one) != Some(&Number(7)) {
        assert!(start.elapsed() < WATCH_TIMEOUT, "the change was not seen");
        thread::sleep(FRAME_INTERVAL);
        watcher.update(&mut files);
        assets.update(&files, &jobs);
    }
}
