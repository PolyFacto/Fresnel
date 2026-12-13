//! What the content browser changes in the game's content, through the file system as any other tool would, so that
//! hot reload sees it: folders made, entries moved, renamed, duplicated and deleted, in every layer holding them
//! (`VirtualFileSystem::move_entry` and the others). Moves rewrite the paths the content's scenes and prefabs name
//! (`crate::references`), and say which scripts and other files still name the old ones, and which packed sprites
//! must be packed into their new directory from then on.

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use fresnel_assets::{VirtualFileSystem, VirtualPath, simplified_path};
use fresnel_core::{error, info, warn};

use crate::document::{PREFAB_EXTENSION, SCENE_EXTENSION, files_ending_with, files_inside};
use crate::references::{Mention, Move, mentions, rewrite_ron, ron_names};
use crate::thumbnails::SPRITE_FILE;

/// How Luau scripts end.
pub(crate) const SCRIPT_EXTENSION: &str = ".luau";
/// How RON files end: scenes, prefabs, the content's settings.
const RON_EXTENSION: &str = ".ron";

/// A change to the content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ContentOp {
    /// Makes a folder at this path.
    NewFolder(VirtualPath),
    /// Moves each entry to its path, in order: into a folder, or renamed.
    Move(Vec<Move>),
    /// Copies an entry to a new path beside it.
    Duplicate { from: VirtualPath, to: VirtualPath },
    /// Deletes these entries, for good.
    Delete(Vec<VirtualPath>),
}

/// What a change to the content did, and what the developer must know about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ContentReport {
    /// What was done, as a sentence.
    pub(crate) done: String,
    /// The entries moved, in order.
    pub(crate) moves: Vec<Move>,
    /// The scenes and prefabs whose paths were rewritten.
    pub(crate) rewritten: Vec<VirtualPath>,
    /// The lines of scripts and other files still naming a path moved, or deleted, by file.
    pub(crate) mentions: Vec<(VirtualPath, Mention)>,
    /// The packed sprites moved, and their directory on disk now, which their next `pack` must write to.
    pub(crate) sprites: Vec<(VirtualPath, PathBuf)>,
    /// What could not be done.
    pub(crate) problems: Vec<String>,
}

impl ContentReport {
    /// A report of a change that could not be made at all, because of `problem`.
    pub(crate) fn failed(problem: String) -> Self {
        Self {
            problems: vec![problem],
            ..Self::default()
        }
    }

    /// The report's lines, as the browser shows them and the log writes them, what was done first.
    pub(crate) fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.done.is_empty() {
            lines.push(self.done.clone());
        }
        if !self.rewritten.is_empty() {
            let names: Vec<&str> = self.rewritten.iter().map(VirtualPath::as_str).collect();
            lines.push(format!("Paths rewritten in {}", names.join(", ")));
        }
        for (sprite, directory) in &self.sprites {
            lines.push(format!(
                "`{sprite}` is a packed sprite: pack it again with `--output {}`, or `pack` writes it at its old place",
                directory.display()
            ));
        }
        if !self.mentions.is_empty() {
            lines.push("Still named, to change by hand:".to_owned());
        }
        lines.extend(
            self.mentions
                .iter()
                .map(|(path, mention)| format!("    {path}:{}: {}", mention.line, mention.text)),
        );
        lines.extend(self.problems.iter().cloned());
        lines
    }

    /// Writes the report to the log: what was done, what to know as warnings, what failed as errors.
    pub(crate) fn log(&self) {
        if !self.done.is_empty() {
            info!("{}", self.done);
        }
        let mut notice = String::new();
        for line in self.lines().iter().skip(usize::from(!self.done.is_empty())) {
            if !self.problems.contains(line) {
                let _ = writeln!(notice, "{line}");
            }
        }
        if !notice.is_empty() {
            warn!("{}", notice.trim_end());
        }
        for problem in &self.problems {
            error!("{problem}");
        }
    }
}

/// Makes `op` in the content `files`; returns what it did.
pub(crate) fn apply(files: &mut VirtualFileSystem, op: &ContentOp) -> ContentReport {
    match op {
        ContentOp::NewFolder(path) => match files.create_directory(path) {
            Ok(physical) => ContentReport {
                done: format!(
                    "Folder `{path}` made at `{}`",
                    simplified_path(&physical).display()
                ),
                ..ContentReport::default()
            },
            Err(problem) => ContentReport::failed(format!("cannot make `{path}`: {problem}")),
        },
        ContentOp::Move(moves) => move_entries(files, moves),
        ContentOp::Duplicate { from, to } => match files.copy_entry(from, to) {
            Ok(()) => ContentReport {
                done: format!("`{from}` duplicated as `{to}`"),
                ..ContentReport::default()
            },
            Err(problem) => ContentReport::failed(format!("cannot duplicate `{from}`: {problem}")),
        },
        ContentOp::Delete(paths) => delete(files, paths),
    }
}

/// Moves each of `moves` in `files`, then rewrites the paths of the scenes and prefabs naming them.
fn move_entries(files: &mut VirtualFileSystem, moves: &[Move]) -> ContentReport {
    let mut report = ContentReport::default();
    for (from, to) in moves {
        match files.move_entry(from, to) {
            Ok(()) => report.moves.push((from.clone(), to.clone())),
            Err(problem) => report
                .problems
                .push(format!("cannot move `{from}` to `{to}`: {problem}")),
        }
    }
    report.done = match report.moves.as_slice() {
        [] => return report,
        [(from, to)] if from.parent() == to.parent() => {
            format!("`{from}` renamed `{}`", to.file_name())
        }
        [(from, to)] => format!("`{from}` moved to `{to}`"),
        moved => format!("{} entries moved to `{}`", moved.len(), moved[0].1.parent()),
    };
    rewrite_references(files, &mut report);
    for (from, to) in report.moves.clone() {
        for file in pointing_files(files) {
            report
                .mentions
                .extend(file_mentions(files, &file, &from).map(|mention| (file.clone(), mention)));
        }
        report.sprites.extend(packed_sprites(files, &to));
    }
    report
}

/// Rewrites the paths the scenes and prefabs of `files` name after the moves of `report`, recording which.
fn rewrite_references(files: &mut VirtualFileSystem, report: &mut ContentReport) {
    let mut touched = Vec::new();
    for path in rewritable_files(files) {
        let Ok(file) = files.open(&path) else {
            continue;
        };
        let Ok(text) = String::from_utf8(file.read().unwrap_or_default()) else {
            continue;
        };
        let Some(rewritten) = rewrite_ron(&text, &report.moves) else {
            continue;
        };
        let physical = file.physical_path().to_owned();
        match fs::write(&physical, rewritten) {
            Ok(()) => {
                touched.push(physical);
                report.rewritten.push(path);
            }
            Err(problem) => report.problems.push(format!(
                "cannot rewrite the paths of `{path}` (`{}`): {problem}",
                physical.display()
            )),
        }
    }
    if let Err(problem) = files.refresh(&touched) {
        report.problems.push(problem.to_string());
    }
}

/// Deletes each of `paths` from `files`.
fn delete(files: &mut VirtualFileSystem, paths: &[VirtualPath]) -> ContentReport {
    let mut report = ContentReport::default();
    let mut deleted = Vec::new();
    for path in paths {
        match files.remove_entry(path) {
            Ok(()) => deleted.push(path.as_str()),
            Err(problem) => report
                .problems
                .push(format!("cannot delete `{path}`: {problem}")),
        }
    }
    if !deleted.is_empty() {
        report.done = format!("Deleted: {}", deleted.join(", "));
    }
    report
}

/// What in the content `files` names `paths` or a path inside them: the scenes and prefabs naming them, and the
/// lines of scripts and other files mentioning them, each as a line to show.
pub(crate) fn references_to(files: &VirtualFileSystem, paths: &[VirtualPath]) -> Vec<String> {
    let mut found = Vec::new();
    for file in rewritable_files(files) {
        let text = read_text(files, &file);
        if paths.iter().any(|path| ron_names(&text, path)) {
            found.push(file.to_string());
        }
    }
    for file in pointing_files(files) {
        for path in paths {
            found.extend(
                file_mentions(files, &file, path)
                    .map(|mention| format!("{file}:{}: {}", mention.line, mention.text)),
            );
        }
    }
    found
}

/// The scenes and prefabs of the content `files`, whose paths follow moves.
fn rewritable_files(files: &VirtualFileSystem) -> Vec<VirtualPath> {
    let mut found = files_ending_with(files, SCENE_EXTENSION);
    found.extend(files_ending_with(files, PREFAB_EXTENSION));
    found
}

/// The files of the content `files` that may name paths but are only pointed at: Luau scripts, and RON files other
/// than scenes, prefabs and packed sprites' descriptions (written by the tools).
fn pointing_files(files: &VirtualFileSystem) -> Vec<VirtualPath> {
    let mut found = files_ending_with(files, SCRIPT_EXTENSION);
    found.extend(
        files_ending_with(files, RON_EXTENSION)
            .into_iter()
            .filter(|path| {
                let name = path.as_str();
                !name.ends_with(SCENE_EXTENSION)
                    && !name.ends_with(PREFAB_EXTENSION)
                    && path.file_name() != SPRITE_FILE
            }),
    );
    found
}

/// The text of the file at `path` of `files`: empty if it cannot be read as text.
fn read_text(files: &VirtualFileSystem, path: &VirtualPath) -> String {
    files
        .read(path)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_default()
}

/// The lines of the file at `file` of `files` mentioning `path`.
fn file_mentions(
    files: &VirtualFileSystem,
    file: &VirtualPath,
    path: &VirtualPath,
) -> impl Iterator<Item = Mention> {
    mentions(&read_text(files, file), path).into_iter()
}

/// The packed sprites at or inside `path` of `files`, each with its directory on disk in the top layer holding it.
fn packed_sprites(files: &VirtualFileSystem, path: &VirtualPath) -> Vec<(VirtualPath, PathBuf)> {
    let suffix = format!("/{SPRITE_FILE}");
    let descriptions = files_inside(files, path, &suffix);
    descriptions
        .into_iter()
        .filter_map(|description| {
            let sprite = description.parent();
            let directory = files.physical_paths(&sprite).pop()?;
            Some((sprite, simplified_path(&directory)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestContent;

    fn path(text: &str) -> VirtualPath {
        VirtualPath::new(text).expect("a valid test path")
    }

    #[test]
    fn a_moved_sprite_is_renamed_in_scenes_and_prefabs_and_pointed_at_elsewhere() {
        let content = TestContent::new("content_ops_move");
        content
            .file("sprites/cup/sprite.ron", "(model: \"art/cup.blend\")")
            .file(
                "scenes/course.scene.ron",
                "// the hole\n(entities: {1: (AnimatedSprite: (sprite: \"sprites/cup/sprite.ron\"))})\n",
            )
            .file(
                "prefabs/cup.prefab.ron",
                "(entities: {1: (AnimatedSprite: (sprite: \"sprites/cup/sprite.ron\"))})",
            )
            .file("scripts/rules.luau", "-- rules\nlocal cup = \"sprites/cup/sprite.ron\"\n");
        let mut files = content.mount();

        let report = apply(
            &mut files,
            &ContentOp::Move(vec![(path("sprites/cup"), path("sprites/pieces/cup"))]),
        );
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        assert_eq!(
            report.rewritten,
            [
                path("scenes/course.scene.ron"),
                path("prefabs/cup.prefab.ron")
            ]
        );
        assert_eq!(
            content.read("scenes/course.scene.ron"),
            "// the hole\n(entities: {1: (AnimatedSprite: (sprite: \"sprites/pieces/cup/sprite.ron\"))})\n"
        );
        assert_eq!(report.mentions.len(), 1);
        assert_eq!(report.mentions[0].0, path("scripts/rules.luau"));
        assert_eq!(report.mentions[0].1.line, 2);
        assert_eq!(
            report.sprites,
            [(
                path("sprites/pieces/cup"),
                content.root.join("sprites").join("pieces").join("cup")
            )]
        );
    }

    #[test]
    fn what_names_a_deleted_entry_is_found_before() {
        let content = TestContent::new("content_ops_references");
        content
            .file("sprites/cup/sprite.ron", "()")
            .file(
                "scenes/course.scene.ron",
                "(sprite: \"sprites/cup/sprite.ron\")",
            )
            .file("scripts/rules.luau", "local cup = \"sprites/cup\"\n");
        let files = content.mount();
        assert_eq!(
            references_to(&files, &[path("sprites")]),
            [
                "scenes/course.scene.ron",
                "scripts/rules.luau:1: local cup = \"sprites/cup\""
            ]
        );
        assert!(references_to(&files, &[path("scripts")]).is_empty());
    }

    #[test]
    fn a_failed_move_changes_nothing_and_says_why() {
        let content = TestContent::new("content_ops_refused");
        content.file("a.txt", "a").file("b.txt", "b");
        let mut files = content.mount();
        let report = apply(
            &mut files,
            &ContentOp::Move(vec![(path("a.txt"), path("b.txt"))]),
        );
        assert!(report.moves.is_empty());
        assert_eq!(report.problems.len(), 1);
        assert_eq!(content.read("b.txt"), "b");
    }
}
