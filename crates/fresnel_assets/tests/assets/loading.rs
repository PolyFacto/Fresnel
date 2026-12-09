//! Loading assets in the background: states, deduplication by path, failures.

use std::fmt;
use std::fs;
use std::num::NonZeroUsize;
use std::thread;

use fresnel_assets::{Asset, Assets, Handle, LoadState, VirtualFileSystem};
use fresnel_jobs::JobSystem;

use crate::common::{Content, mount, path};

/// Content of a file whose decoder panics.
const PANIC: &str = "panic";

/// A test asset: a file holding a number, as text.
#[derive(Debug, PartialEq, Eq)]
struct Number(u32);

#[derive(Debug)]
struct NotANumber;

impl fmt::Display for NotANumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a number")
    }
}

impl std::error::Error for NotANumber {}

impl Asset for Number {
    type Error = NotANumber;

    fn decode(bytes: &[u8]) -> Result<Self, Self::Error> {
        let text = std::str::from_utf8(bytes).map_err(|_| NotANumber)?;
        assert_ne!(text, PANIC, "the test asks the decoder to panic");
        text.parse().map(Number).map_err(|_| NotANumber)
    }
}

/// A pool of `worker_count` workers.
fn pool(worker_count: usize) -> JobSystem {
    let worker_count = NonZeroUsize::new(worker_count).expect("tests ask for at least one worker");
    JobSystem::with_worker_count(worker_count).expect("the test machine can create threads")
}

/// The content of the test `test`: files holding numbers, an invalid one, one whose decoder panics, and a
/// directory.
fn numbers(test: &str) -> (Content, VirtualFileSystem) {
    let content = Content::new(test, "base");
    content
        .file("one.txt", "1")
        .file("two.txt", "2")
        .file("invalid.txt", "one")
        .file("panic.txt", PANIC)
        .directory("folder");
    let files = mount(&[&content]);
    (content, files)
}

/// Updates `assets` as frames would, until `handle` is no longer loading; returns its state.
fn settle(assets: &mut Assets<Number>, jobs: &JobSystem, handle: Handle<Number>) -> LoadState {
    loop {
        assets.update(jobs);
        match assets.state(handle) {
            Some(LoadState::Loading) => thread::yield_now(),
            Some(state) => return state,
            None => panic!("{handle:?} comes from these assets"),
        }
    }
}

#[test]
fn an_asset_is_loading_until_an_update_collects_it() {
    let (_content, files) = numbers("load_loading_then_ready");
    let jobs = pool(2);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("one.txt"));
    assert_eq!(assets.state(one), Some(LoadState::Loading));
    assert_eq!(assets.get(one), None);
    assert_eq!(settle(&mut assets, &jobs, one), LoadState::Ready);
    assert_eq!(assets.get(one), Some(&Number(1)));
}

#[test]
fn a_path_asked_twice_is_loaded_once() {
    let (content, files) = numbers("load_loaded_once");
    let jobs = pool(2);
    let mut assets = Assets::<Number>::new();
    let first = assets.load(&files, &path("one.txt"));
    assert_eq!(
        assets.load(&files, &path("one.txt")),
        first,
        "while loading"
    );
    settle(&mut assets, &jobs, first);
    // Were the file read again, the asset would change.
    content.file("one.txt", "11");
    assert_eq!(assets.load(&files, &path("one.txt")), first, "once ready");
    assets.update(&jobs);
    assert_eq!(assets.get(first), Some(&Number(1)));
    let two = assets.load(&files, &path("two.txt"));
    assert_ne!(two, first);
    assert_eq!(assets.handles().collect::<Vec<_>>(), [first, two]);
}

#[test]
fn a_path_no_layer_holds_as_a_file_fails_at_once() {
    let (_content, files) = numbers("load_missing");
    let mut assets = Assets::<Number>::new();
    for missing in ["three.txt", "folder"] {
        let handle = assets.load(&files, &path(missing));
        assert_eq!(assets.state(handle), Some(LoadState::Failed), "{missing}");
    }
}

#[test]
fn invalid_content_and_panicking_decoders_fail_without_stopping_other_loads() {
    let (_content, files) = numbers("load_invalid");
    let jobs = pool(2);
    let mut assets = Assets::<Number>::new();
    let invalid = assets.load(&files, &path("invalid.txt"));
    let panicking = assets.load(&files, &path("panic.txt"));
    let two = assets.load(&files, &path("two.txt"));
    assert_eq!(settle(&mut assets, &jobs, invalid), LoadState::Failed);
    assert_eq!(settle(&mut assets, &jobs, panicking), LoadState::Failed);
    assert_eq!(settle(&mut assets, &jobs, two), LoadState::Ready);
    assert_eq!(assets.get(invalid), None);
}

#[test]
fn a_file_deleted_before_it_is_read_fails() {
    let (content, files) = numbers("load_deleted");
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("one.txt"));
    fs::remove_file(content.root.join("one.txt")).expect("the test file can be deleted");
    assert_eq!(settle(&mut assets, &jobs, one), LoadState::Failed);
}

#[test]
fn a_failed_asset_stays_failed() {
    let (content, files) = numbers("load_stays_failed");
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let invalid = assets.load(&files, &path("invalid.txt"));
    settle(&mut assets, &jobs, invalid);
    content.file("invalid.txt", "3");
    assert_eq!(assets.load(&files, &path("invalid.txt")), invalid);
    assets.update(&jobs);
    assert_eq!(assets.state(invalid), Some(LoadState::Failed));
}

/// Far more loads than the job system's queue for outside threads holds: they wait their turn in the assets.
#[test]
fn many_loads_finish_on_a_single_worker() {
    let asset_count = 200;
    let content = Content::new("load_many", "base");
    for value in 0..asset_count {
        content.file(&format!("{value}.txt"), &value.to_string());
    }
    let files = mount(&[&content]);
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let handles: Vec<_> = (0..asset_count)
        .map(|value| assets.load(&files, &path(&format!("{value}.txt"))))
        .collect();
    for (value, handle) in (0..asset_count).zip(handles) {
        assert_eq!(settle(&mut assets, &jobs, handle), LoadState::Ready);
        assert_eq!(assets.get(handle), Some(&Number(value)));
    }
}

#[test]
fn added_assets_are_ready_at_once() {
    let mut assets = Assets::new();
    let added = assets.add(Number(7));
    assert_eq!(assets.state(added), Some(LoadState::Ready));
    assert_eq!(assets.get(added), Some(&Number(7)));
    assert_eq!(assets.state(Handle::from_index(1)), None, "never given");
}
