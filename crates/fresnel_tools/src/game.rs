//! The game the tools work for: its project settings, and its root, the directory of its project settings file,
//! which the model paths the tools record start from (ADR 0072): the same on every machine the game's repository
//! is cloned to, and what the editor knows.

use std::fs;
use std::path::{Component, Path, PathBuf};

use fresnel_assets::{PackSettings, ProjectSettings};

use crate::error::Error;

/// Separates the names of a path the tools record, whatever the platform.
const SEPARATOR: &str = "/";
/// What names the directory above in a path.
const PARENT: &str = "..";

/// A game: its project settings, read from the file at its root.
#[derive(Debug)]
pub(crate) struct Game {
    /// Its project settings.
    pub(crate) settings: ProjectSettings,
    /// The project settings file, as given.
    project_file: PathBuf,
    /// Its root, as given: the project settings file's directory, empty for the working directory.
    root: PathBuf,
}

impl Game {
    /// The game whose project settings file is `project_file`.
    ///
    /// # Errors
    ///
    /// [`Error::Settings`] if the file cannot be read or is invalid.
    pub(crate) fn load(project_file: &Path) -> Result<Self, Error> {
        Ok(Self {
            settings: ProjectSettings::load(project_file)?,
            project_file: project_file.to_owned(),
            root: project_file.parent().unwrap_or(Path::new("")).to_owned(),
        })
    }

    /// The project settings file.
    pub(crate) fn project_file(&self) -> &Path {
        &self.project_file
    }

    /// Where the model `model`, a path from the game's root as the tools record it, lies.
    pub(crate) fn model(&self, model: &str) -> PathBuf {
        PackSettings::model_at(&self.root, model)
    }

    /// The path of the file at `path` from the game's root, its names separated by `/`, climbing out of the root
    /// with `..` if it lies elsewhere: `None` if the file cannot be found, or no path leads there from the root
    /// (another drive), or its names are not Unicode.
    pub(crate) fn path_from_root(&self, path: &Path) -> Option<String> {
        let root = if self.root.as_os_str().is_empty() {
            Path::new(".")
        } else {
            &self.root
        };
        relative_path(&fs::canonicalize(root).ok()?, &fs::canonicalize(path).ok()?)
    }
}

/// The path from the directory `from` to `to`, both absolute, its names separated by `/`: `None` if they share
/// no prefix or root (two drives), or a name is not Unicode.
fn relative_path(from: &Path, to: &Path) -> Option<String> {
    let from: Vec<_> = from.components().collect();
    let to: Vec<_> = to.components().collect();
    let shared = from
        .iter()
        .zip(&to)
        .take_while(|(from, to)| from == to)
        .count();
    let is_anchored =
        |component: &Component<'_>| matches!(component, Component::Prefix(_) | Component::RootDir);
    if !from[..shared].iter().any(is_anchored) {
        return None;
    }
    let mut names = vec![PARENT; from.len() - shared];
    for component in &to[shared..] {
        names.push(component.as_os_str().to_str()?);
    }
    Some(names.join(SEPARATOR))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TemporaryDirectory;

    #[test]
    fn paths_inside_the_root_go_down_from_it() {
        assert_eq!(
            relative_path(Path::new("/game"), Path::new("/game/art/hero.blend")).as_deref(),
            Some("art/hero.blend")
        );
    }

    #[test]
    fn paths_outside_the_root_climb_out_of_it() {
        assert_eq!(
            relative_path(
                Path::new("/work/crates/content"),
                Path::new("/work/target/kit/cup.blend")
            )
            .as_deref(),
            Some("../../target/kit/cup.blend")
        );
    }

    #[cfg(windows)]
    #[test]
    fn no_path_leads_to_another_drive() {
        assert_eq!(
            relative_path(Path::new(r"C:\game"), Path::new(r"D:\art\hero.blend")),
            None
        );
    }

    #[test]
    fn a_model_is_found_again_from_its_path_from_the_root() {
        let directory = TemporaryDirectory::new("game_paths");
        directory.write(Path::new("game/project.ron"), b"()");
        directory.write(Path::new("art/hero.blend"), b"");
        let game = Game::load(&directory.path().join("game/project.ron")).expect("valid");
        let model = directory.path().join("art/hero.blend");
        let recorded = game.path_from_root(&model).expect("a path leads there");
        assert_eq!(recorded, "../art/hero.blend");
        assert_eq!(
            fs::canonicalize(game.model(&recorded)).ok(),
            fs::canonicalize(&model).ok()
        );
    }
}
