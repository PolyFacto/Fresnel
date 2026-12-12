//! Loading assets in the background: states, deduplication by path, failures.

use std::fs;

use fresnel_assets::{Assets, Handle, LoadState, VirtualFileSystem};

use crate::common::{Content, Number, PANIC, mount, path, pool, settle};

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

#[test]
fn an_asset_is_loading_until_an_update_collects_it() {
    let (_content, files) = numbers("load_loading_then_ready");
    let jobs = pool(2);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("one.txt"));
    assert_eq!(assets.state(one), Some(LoadState::Loading));
    assert_eq!(assets.get(one), None);
    assert_eq!(settle(&mut assets, &files, &jobs, one), LoadState::Ready);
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
    settle(&mut assets, &files, &jobs, first);
    // Were the file read again, the asset would change.
    content.file("one.txt", "11");
    assert_eq!(assets.load(&files, &path("one.txt")), first, "once ready");
    assets.update(&files, &jobs);
    assert_eq!(assets.get(first), Some(&Number(1)));
    let two = assets.load(&files, &path("two.txt"));
    assert_ne!(two, first);
    assert_eq!(assets.path(two), Some(&path("two.txt")));
    assert_eq!(assets.handles().collect::<Vec<_>>(), [first, two]);
}

#[test]
fn a_path_no_layer_holds_as_a_file_fails_at_once() {
    let (_content, files) = numbers("load_missing");
    let mut assets = Assets::<Number>::new();
    for missing in ["three.txt", "folder"] {
        let handle = assets.load(&files, &path(missing));
        assert_eq!(assets.state(handle), Some(LoadState::Failed), "{missing}");
        assert_eq!(assets.path(handle), Some(&path(missing)), "{missing}");
    }
}

/// What a component added in the editor holds until its file is chosen: no file is opened, and the empty path stays
/// to be written back.
#[test]
fn the_empty_path_names_no_file_and_fails_at_once() {
    let (_content, files) = numbers("load_empty_path");
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let none = assets.load(&files, &path(""));
    assert_eq!(assets.state(none), Some(LoadState::Failed));
    assert_eq!(assets.path(none), Some(&path("")));
    assert_eq!(assets.load(&files, &path("")), none, "asked again");
    assert_eq!(settle(&mut assets, &files, &jobs, none), LoadState::Failed);
}

#[test]
fn invalid_content_and_panicking_decoders_fail_without_stopping_other_loads() {
    let (_content, files) = numbers("load_invalid");
    let jobs = pool(2);
    let mut assets = Assets::<Number>::new();
    let invalid = assets.load(&files, &path("invalid.txt"));
    let panicking = assets.load(&files, &path("panic.txt"));
    let two = assets.load(&files, &path("two.txt"));
    assert_eq!(
        settle(&mut assets, &files, &jobs, invalid),
        LoadState::Failed
    );
    assert_eq!(
        settle(&mut assets, &files, &jobs, panicking),
        LoadState::Failed
    );
    assert_eq!(settle(&mut assets, &files, &jobs, two), LoadState::Ready);
    assert_eq!(assets.get(invalid), None);
}

#[test]
fn a_file_deleted_before_it_is_read_fails() {
    let (content, files) = numbers("load_deleted");
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("one.txt"));
    fs::remove_file(content.root.join("one.txt")).expect("the test file can be deleted");
    assert_eq!(settle(&mut assets, &files, &jobs, one), LoadState::Failed);
}

/// Without hot reload, nothing asks to load a failed asset again.
#[test]
fn a_failed_asset_stays_failed() {
    let (content, files) = numbers("load_stays_failed");
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let invalid = assets.load(&files, &path("invalid.txt"));
    settle(&mut assets, &files, &jobs, invalid);
    content.file("invalid.txt", "3");
    assert_eq!(assets.load(&files, &path("invalid.txt")), invalid);
    assets.update(&files, &jobs);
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
        assert_eq!(settle(&mut assets, &files, &jobs, handle), LoadState::Ready);
        assert_eq!(assets.get(handle), Some(&Number(value)));
    }
}

#[test]
fn added_assets_are_ready_at_once() {
    let mut assets = Assets::new();
    let added = assets.add(Number(7));
    assert_eq!(assets.state(added), Some(LoadState::Ready));
    assert_eq!(assets.get(added), Some(&Number(7)));
    assert_eq!(assets.path(added), None, "made in code");
    assert_eq!(assets.state(Handle::from_index(1)), None, "never given");
    assert_eq!(assets.path(Handle::from_index(1)), None, "never given");
}
