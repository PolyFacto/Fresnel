//! Layers mounted from real directories: override order, listings across layers, exact names and skipped entries.

use std::fs;
use std::path::PathBuf;

use fresnel_assets::{EntryKind, Error, VirtualFileSystem, VirtualPath};

/// A directory of test content, emptied when created, under Cargo's temporary directory for integration tests.
struct Content {
    root: PathBuf,
}

impl Content {
    /// The directory `layer` of the test `test`, each test using its own name so tests can run in parallel.
    fn new(test: &str, layer: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(test)
            .join(layer);
        if root.exists() {
            fs::remove_dir_all(&root).expect("the previous run's content can be removed");
        }
        fs::create_dir_all(&root).expect("the content directory can be created");
        Self { root }
    }

    /// Writes `contents` to the file at `path`, `/`-separated, creating its directories.
    fn file(&self, path: &str, contents: &str) -> &Self {
        let physical = self.root.join(path);
        let parent = physical.parent().expect("a file lies in a directory");
        fs::create_dir_all(parent).expect("the file's directories can be created");
        fs::write(physical, contents).expect("the file can be written");
        self
    }

    /// Creates the directory at `path`, `/`-separated.
    fn directory(&self, path: &str) -> &Self {
        fs::create_dir_all(self.root.join(path)).expect("the directory can be created");
        self
    }
}

fn path(text: &str) -> VirtualPath {
    VirtualPath::new(text).expect("test paths are valid")
}

/// Mounts each content directory as a layer, in order.
fn mount(layers: &[&Content]) -> VirtualFileSystem {
    let mut file_system = VirtualFileSystem::new();
    for (position, content) in layers.iter().enumerate() {
        file_system
            .mount_directory(format!("layer {position}"), &content.root)
            .expect("test content can be mounted");
    }
    file_system
}

fn read_text(file_system: &VirtualFileSystem, text: &str) -> String {
    let bytes = file_system
        .read(&path(text))
        .expect("the test file can be read");
    String::from_utf8(bytes).expect("test files hold text")
}

/// The paths and kinds listed in the directory `text`.
fn listing(file_system: &VirtualFileSystem, text: &str) -> Vec<(String, EntryKind)> {
    file_system
        .list(&path(text))
        .expect("the test directory can be listed")
        .map(|entry| (entry.path.to_string(), entry.kind))
        .collect()
}

#[test]
fn last_mounted_layer_overrides_files() {
    let base = Content::new("override", "base");
    base.file("items/sword.ron", "base sword")
        .file("items/shield.ron", "base shield");
    let first = Content::new("override", "first");
    first.file("items/sword.ron", "first sword");
    let second = Content::new("override", "second");
    second.file("items/sword.ron", "second sword");

    let file_system = mount(&[&base, &first, &second]);
    assert_eq!(read_text(&file_system, "items/sword.ron"), "second sword");
    assert_eq!(read_text(&file_system, "items/shield.ron"), "base shield");

    let reversed = mount(&[&second, &first, &base]);
    assert_eq!(read_text(&reversed, "items/sword.ron"), "base sword");
}

#[test]
fn directories_list_every_layer_once_sorted() {
    let base = Content::new("listing", "base");
    base.file("items/sword.ron", "")
        .file("items/axe.ron", "")
        .file("items/rare/crown.ron", "")
        .file("readme.txt", "");
    let layer = Content::new("listing", "mod");
    layer
        .file("items/sword.ron", "")
        .file("items/bow.ron", "")
        .file("items/rare/ring.ron", "")
        .directory("items/empty");

    let file_system = mount(&[&base, &layer]);
    let file = EntryKind::File;
    let directory = EntryKind::Directory;
    assert_eq!(
        listing(&file_system, "items"),
        [
            ("items/axe.ron".to_owned(), file),
            ("items/bow.ron".to_owned(), file),
            ("items/empty".to_owned(), directory),
            ("items/rare".to_owned(), directory),
            ("items/sword.ron".to_owned(), file),
        ]
    );
    assert_eq!(
        listing(&file_system, ""),
        [
            ("items".to_owned(), directory),
            ("readme.txt".to_owned(), file)
        ]
    );
    assert!(listing(&file_system, "items/empty").is_empty());
}

#[test]
fn existence_covers_files_and_directories_of_every_layer() {
    let base = Content::new("existence", "base");
    base.file("sprites/hero.png", "");
    let layer = Content::new("existence", "mod");
    layer.file("sprites/goblin.png", "").directory("sounds");

    let file_system = mount(&[&base, &layer]);
    for present in [
        "",
        "sprites",
        "sprites/hero.png",
        "sprites/goblin.png",
        "sounds",
    ] {
        assert!(file_system.exists(&path(present)), "{present}");
    }
    for absent in ["sprites/orc.png", "music", "sprites/hero.png/frame"] {
        assert!(!file_system.exists(&path(absent)), "{absent}");
    }
}

#[test]
fn names_must_match_the_disk_exactly_on_every_platform() {
    let base = Content::new("exact_case", "base");
    base.file("Sprites/Hero.png", "hero");

    let file_system = mount(&[&base]);
    assert_eq!(read_text(&file_system, "Sprites/Hero.png"), "hero");
    for wrong in ["sprites/hero.png", "Sprites/hero.png", "SPRITES/HERO.PNG"] {
        assert!(!file_system.exists(&path(wrong)), "{wrong}");
        assert!(
            matches!(file_system.read(&path(wrong)), Err(Error::NotFound { .. })),
            "{wrong}"
        );
    }
}

#[test]
fn overriding_needs_the_exact_spelling() {
    let base = Content::new("override_case", "base");
    base.file("Hero.png", "base");
    let layer = Content::new("override_case", "mod");
    layer.file("hero.png", "mod");

    let file_system = mount(&[&base, &layer]);
    assert_eq!(read_text(&file_system, "Hero.png"), "base");
    assert_eq!(read_text(&file_system, "hero.png"), "mod");
}

#[test]
fn reading_or_listing_the_wrong_kind_fails() {
    let base = Content::new("wrong_kind", "base");
    base.file("sprites/hero.png", "");

    let file_system = mount(&[&base]);
    assert!(matches!(
        file_system.read(&path("sprites")),
        Err(Error::NotAFile { .. })
    ));
    assert!(matches!(
        file_system.list(&path("sprites/hero.png")),
        Err(Error::NotADirectory { .. })
    ));
    assert!(matches!(
        file_system.list(&path("music")),
        Err(Error::NotFound { .. })
    ));
}

#[test]
fn a_file_deleted_after_mounting_fails_to_read_with_its_layer() {
    let base = Content::new("deleted", "base");
    base.file("hero.png", "");

    let file_system = mount(&[&base]);
    fs::remove_file(base.root.join("hero.png")).unwrap();
    match file_system.read(&path("hero.png")) {
        Err(Error::Read { path, layer, .. }) => {
            assert_eq!(path.as_str(), "hero.png");
            assert_eq!(layer, "layer 0");
        }
        other => panic!("expected a read error, got {other:?}"),
    }
}

#[test]
fn mounting_a_missing_directory_fails_and_changes_nothing() {
    let base = Content::new("missing", "base");
    base.file("hero.png", "");

    let mut file_system = mount(&[&base]);
    let missing = base.root.join("no such directory");
    match file_system.mount_directory("missing", &missing) {
        Err(Error::Mount {
            layer, directory, ..
        }) => {
            assert_eq!(layer, "missing");
            assert_eq!(directory, missing);
        }
        other => panic!("expected a mount error, got {other:?}"),
    }
    assert!(file_system.exists(&path("hero.png")));
}

/// Linux lets a directory hold names Windows refuses: such content would break on Windows, so it is left out.
#[cfg(target_os = "linux")]
#[test]
fn names_windows_cannot_hold_are_left_out() {
    let base = Content::new("windows_names", "base");
    base.file("sprites/hero.png", "")
        .file("sprites/Goblin.png", "")
        .file("sprites/goblin.png", "")
        .file("sprites/what?.png", "")
        .file("sprites/nul.png", "")
        .file("sprites/back\\slash.png", "");

    let file_system = mount(&[&base]);
    assert_eq!(
        listing(&file_system, "sprites"),
        [("sprites/hero.png".to_owned(), EntryKind::File)]
    );
}
