//! Changes tools make to the content (`dev` feature): entries made, moved, copied and removed in every layer
//! holding them, and assets following their files' moves.

use std::fs;

use fresnel_assets::{Assets, Error, LoadState, VirtualFileSystem};

use crate::common::{Content, Number, mount, path, pool, settle};

/// The file names lying directly in the virtual directory at `directory` of `files`.
fn names(files: &VirtualFileSystem, directory: &str) -> Vec<String> {
    files
        .list(&path(directory))
        .map(|entries| {
            entries
                .map(|entry| entry.path.file_name().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_moved_directory_moves_in_every_layer_holding_it() {
    let (low, high) = (
        Content::new("edit_move", "low"),
        Content::new("edit_move", "high"),
    );
    low.file("sprites/cup/sprite.ron", "1")
        .file("sprites/cup/albedo_0.ftex", "2");
    high.file("sprites/cup/sprite.ron", "3").directory("scenes");
    let mut files = mount(&[&low, &high]);

    files
        .move_entry(&path("sprites/cup"), &path("sprites/pieces/cup"))
        .expect("moved");
    assert!(!files.exists(&path("sprites/cup")), "nothing left behind");
    assert_eq!(
        names(&files, "sprites/pieces/cup"),
        ["albedo_0.ftex", "sprite.ron"]
    );
    assert_eq!(
        files
            .read(&path("sprites/pieces/cup/sprite.ron"))
            .expect("read"),
        b"3",
        "the override moved with its file"
    );
    assert!(
        low.root.join("sprites/pieces/cup/albedo_0.ftex").is_file(),
        "each layer keeps its files"
    );
    assert!(!high.root.join("sprites/pieces/cup/albedo_0.ftex").exists());
}

#[test]
fn moves_into_itself_onto_another_entry_or_of_nothing_are_refused() {
    let content = Content::new("edit_move_refused", "base");
    content
        .file("scenes/course.scene.ron", "1")
        .file("Notes.txt", "2");
    let mut files = mount(&[&content]);

    assert!(matches!(
        files.move_entry(&path("scenes"), &path("scenes/old/scenes")),
        Err(Error::IntoItself { .. })
    ));
    assert!(
        matches!(
            files.move_entry(&path("scenes/course.scene.ron"), &path("notes.txt")),
            Err(Error::Exists { .. })
        ),
        "a name differing only by case"
    );
    assert!(matches!(
        files.move_entry(&path("missing"), &path("elsewhere")),
        Err(Error::NotFound { .. })
    ));
    assert!(files.exists(&path("scenes/course.scene.ron")), "unchanged");
}

#[test]
fn a_name_changes_case_in_place() {
    let content = Content::new("edit_rename_case", "base");
    content.file("Cup.txt", "1");
    let mut files = mount(&[&content]);
    files
        .move_entry(&path("Cup.txt"), &path("cup.txt"))
        .expect("renamed");
    assert_eq!(names(&files, ""), ["cup.txt"]);
}

#[test]
fn an_asset_keeps_its_handle_once_its_file_moved() {
    let content = Content::new("edit_move_asset", "base");
    content.file("numbers/one.txt", "1");
    let mut files = mount(&[&content]);
    let jobs = pool(1);
    let mut assets = Assets::<Number>::new();
    let one = assets.load(&files, &path("numbers/one.txt"));
    settle(&mut assets, &files, &jobs, one);

    files
        .move_entry(&path("numbers"), &path("kept/numbers"))
        .expect("moved");
    assert_eq!(settle(&mut assets, &files, &jobs, one), LoadState::Ready);
    assert_eq!(assets.path(one), Some(&path("kept/numbers/one.txt")));
    assert_eq!(assets.find(&path("kept/numbers/one.txt")), Some(one));
    assert_eq!(assets.find(&path("numbers/one.txt")), None);
    assert_eq!(assets.get(one), Some(&Number(1)));
}

#[test]
fn a_copy_is_made_in_every_layer_and_never_over_an_entry() {
    let (low, high) = (
        Content::new("edit_copy", "low"),
        Content::new("edit_copy", "high"),
    );
    low.file("kit/a.txt", "1");
    high.file("kit/b.txt", "2");
    let mut files = mount(&[&low, &high]);

    files
        .copy_entry(&path("kit"), &path("kit_copy"))
        .expect("copied");
    assert_eq!(names(&files, "kit_copy"), ["a.txt", "b.txt"]);
    assert_eq!(
        names(&files, "kit"),
        ["a.txt", "b.txt"],
        "the original stays"
    );
    assert!(matches!(
        files.copy_entry(&path("kit"), &path("kit_copy")),
        Err(Error::Exists { .. })
    ));
    assert!(matches!(
        files.copy_entry(&path("kit"), &path("kit/inner")),
        Err(Error::IntoItself { .. })
    ));
}

#[test]
fn a_removed_entry_goes_from_every_layer() {
    let (low, high) = (
        Content::new("edit_remove", "low"),
        Content::new("edit_remove", "high"),
    );
    low.file("old/a.txt", "1");
    high.file("old/b.txt", "2").file("kept.txt", "3");
    let mut files = mount(&[&low, &high]);

    files.remove_entry(&path("old")).expect("removed");
    assert!(!files.exists(&path("old")));
    assert!(!low.root.join("old").exists() && !high.root.join("old").exists());
    assert!(
        matches!(files.remove_entry(&path("")), Err(Error::NotFound { .. })),
        "never a whole layer"
    );
    assert!(files.exists(&path("kept.txt")));
}

#[test]
fn a_new_entry_goes_into_the_top_layer_holding_its_directory() {
    let (low, high) = (
        Content::new("edit_create", "low"),
        Content::new("edit_create", "high"),
    );
    low.directory("sprites");
    high.directory("scenes");
    let mut files = mount(&[&low, &high]);

    let folder = files
        .create_directory(&path("sprites/pieces"))
        .expect("made");
    assert_eq!(folder, low.root.join("sprites").join("pieces"));
    let file = files
        .create_file(&path("levels/one.scene.ron"), b"()")
        .expect("written");
    assert_eq!(
        file,
        high.root.join("levels").join("one.scene.ron"),
        "the root's top layer"
    );
    assert_eq!(fs::read(&file).expect("read"), b"()");
    assert!(files.exists(&path("sprites/pieces")) && files.exists(&path("levels/one.scene.ron")));
    assert!(
        matches!(
            files.create_file(&path("levels/one.scene.ron"), b""),
            Err(Error::Exists { .. })
        ),
        "never replaced"
    );
    assert_eq!(files.physical_paths(&path("sprites/pieces")), [folder]);
}
