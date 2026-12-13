//! Virtual paths: one spelling for a file on every platform, checked against the rules of all of them.

use std::borrow::Borrow;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::Error;

/// Separator between the names of a virtual path, on every platform.
pub(crate) const SEPARATOR: char = '/';

/// Characters Windows refuses in a file name, besides the separators and the control characters.
const FORBIDDEN_CHARACTERS: [char; 7] = ['<', '>', ':', '"', '|', '?', '*'];

/// Device names Windows reserves, whatever their case and extension (`nul.png` cannot exist).
const RESERVED_NAMES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// Numbered device names Windows reserves when followed by one digit (`COM1`, `LPT9`), whatever their case and
/// extension.
const RESERVED_NUMBERED_NAMES: [&str; 2] = ["COM", "LPT"];

/// Why a virtual path, or a name on disk, is refused.
///
/// Every rule is one a target platform imposes: a path that passes them all names the same file on Windows and on
/// Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PathRule {
    /// A name is empty: the path starts or ends with `/`, or holds `//`.
    EmptyName,
    /// A name is `.` or `..`: virtual paths are always written in full, from the content's root.
    RelativeName,
    /// The path holds a `\`: virtual paths separate their names with `/` on every platform.
    Backslash,
    /// A name holds a control character or one Windows refuses (`< > : " | ? *`).
    ForbiddenCharacter(char),
    /// A name ends with `.` or a space, which Windows drops.
    TrailingDotOrSpace,
    /// A name Windows reserves for a device (`CON`, `PRN`, `AUX`, `NUL`, `COM0`–`COM9`, `LPT0`–`LPT9`), whatever its
    /// case and extension.
    ReservedName,
}

impl fmt::Display for PathRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => write!(f, "a name is empty (leading, trailing or doubled `/`)"),
            Self::RelativeName => write!(
                f,
                "`.` and `..` are not allowed: write the path from the content's root"
            ),
            Self::Backslash => write!(f, "`\\` is not allowed: separate names with `/`"),
            Self::ForbiddenCharacter(character) => {
                write!(f, "the character {character:?} is not allowed in a name")
            }
            Self::TrailingDotOrSpace => {
                write!(f, "a name ends with `.` or a space, which Windows drops")
            }
            Self::ReservedName => write!(f, "a name is reserved for a device on Windows"),
        }
    }
}

/// The path of a file or directory in a [`VirtualFileSystem`](crate::VirtualFileSystem), relative to the root of
/// every layer: `sprites/hero/walk.png`.
///
/// Names are separated by `/` and must match the names on disk exactly, case included, on every platform. A path
/// breaking a [`PathRule`] is refused rather than corrected, so each file has a single spelling. The empty path is
/// the root directory.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VirtualPath(String);

impl VirtualPath {
    /// The root directory, holding the top-level files and directories of every layer.
    pub const ROOT: Self = Self(String::new());

    /// Checks `path` against the [`PathRule`]s and wraps it.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidPath`] if `path` breaks a rule.
    pub fn new(path: impl Into<String>) -> Result<Self, Error> {
        let path = path.into();
        if let Err(rule) = path.split(SEPARATOR).try_for_each(validate_name) {
            // The root is the only path allowed to be empty.
            if !path.is_empty() {
                return Err(Error::InvalidPath { path, rule });
            }
        }
        Ok(Self(path))
    }

    /// The path of the entry `name` inside this directory.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidPath`] if `name` breaks a [`PathRule`], or holds a `/`.
    pub fn join(&self, name: &str) -> Result<Self, Error> {
        let path = if self.is_root() {
            name.to_owned()
        } else {
            format!("{}{SEPARATOR}{name}", self.0)
        };
        let rule = if name.contains(SEPARATOR) {
            Err(PathRule::ForbiddenCharacter(SEPARATOR))
        } else {
            validate_name(name)
        };
        match rule {
            Ok(()) => Ok(Self(path)),
            Err(rule) => Err(Error::InvalidPath { path, rule }),
        }
    }

    /// The path as written, `/`-separated; empty for the root.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this is the root directory.
    #[must_use]
    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// The last name of the path (`walk.png` for `sprites/hero/walk.png`); empty for the root.
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.0.rsplit(SEPARATOR).next().unwrap_or_default()
    }

    /// The directory holding this entry (`sprites/hero` for `sprites/hero/walk.png`): the root for a top-level
    /// entry, and for the root itself.
    #[must_use]
    pub fn parent(&self) -> Self {
        Self(
            self.0
                .rsplit_once(SEPARATOR)
                .map_or_else(String::new, |(parent, _)| parent.to_owned()),
        )
    }

    /// Whether this path is `ancestor`, or lies inside it, at any depth: every path lies inside the root.
    #[must_use]
    pub fn is_within(&self, ancestor: &Self) -> bool {
        self == ancestor || self.0.starts_with(&ancestor.descendant_prefix())
    }

    /// This path once the entry at `from` moved to `to`: `to` itself, or the same place inside `to` for a path
    /// inside `from` (`sprites/pieces/cup/sprite.ron` for `sprites/cup/sprite.ron`, `sprites/cup` having moved to
    /// `sprites/pieces/cup`); `None` for a path the move leaves where it is. The root never moves.
    #[must_use]
    pub fn moved(&self, from: &Self, to: &Self) -> Option<Self> {
        if from.is_root() {
            return None;
        }
        if self == from {
            return Some(to.clone());
        }
        let rest = self.0.strip_prefix(&from.descendant_prefix())?;
        Some(Self(format!("{}{rest}", to.descendant_prefix())))
    }

    /// The names of the path, from the root down; none for the root.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        // A valid path never ends with `/`, and the root yields no name.
        self.0.split_terminator(SEPARATOR)
    }

    /// The text every descendant of this directory starts with: `dir/`, or nothing for the root.
    pub(crate) fn descendant_prefix(&self) -> String {
        if self.is_root() {
            String::new()
        } else {
            format!("{}{SEPARATOR}", self.0)
        }
    }

    /// Whether this path lies directly in the directory whose [`descendant_prefix`](Self::descendant_prefix) is
    /// `prefix`, rather than deeper.
    pub(crate) fn is_child_of_prefix(&self, prefix: &str) -> bool {
        self.0
            .strip_prefix(prefix)
            .is_some_and(|rest| !rest.is_empty() && !rest.contains(SEPARATOR))
    }
}

impl fmt::Display for VirtualPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Lets ordered collections of paths be searched by text, in the same order: a path orders as its text does.
impl Borrow<str> for VirtualPath {
    fn borrow(&self) -> &str {
        &self.0
    }
}

/// Written in files as its text: `"sprites/hero.png"`.
impl Serialize for VirtualPath {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

/// Read from files as text, checked against the [`PathRule`]s: a path breaking one is refused, naming the rule.
impl<'de> Deserialize<'de> for VirtualPath {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// Checks one name of a virtual path, or of an entry on disk, against the [`PathRule`]s.
pub(crate) fn validate_name(name: &str) -> Result<(), PathRule> {
    if name.is_empty() {
        return Err(PathRule::EmptyName);
    }
    if name == "." || name == ".." {
        return Err(PathRule::RelativeName);
    }
    if let Some(character) = name.chars().find(|character| {
        character.is_control() || *character == '\\' || FORBIDDEN_CHARACTERS.contains(character)
    }) {
        return Err(if character == '\\' {
            PathRule::Backslash
        } else {
            PathRule::ForbiddenCharacter(character)
        });
    }
    if name.ends_with(['.', ' ']) {
        return Err(PathRule::TrailingDotOrSpace);
    }
    if is_reserved_name(name) {
        return Err(PathRule::ReservedName);
    }
    Ok(())
}

/// Whether Windows reserves `name` for a device: its part before the first `.`, spaces trimmed, is a device name.
fn is_reserved_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    let is_device = |device: &str| stem.eq_ignore_ascii_case(device);
    let is_numbered_device = |device: &str| {
        stem.len() == device.len() + 1
            && stem.is_char_boundary(device.len())
            && stem[..device.len()].eq_ignore_ascii_case(device)
            && stem[device.len()..]
                .bytes()
                .all(|byte| byte.is_ascii_digit())
    };
    RESERVED_NAMES.into_iter().any(is_device)
        || RESERVED_NUMBERED_NAMES.into_iter().any(is_numbered_device)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule_of(path: &str) -> PathRule {
        match VirtualPath::new(path) {
            Err(Error::InvalidPath { rule, .. }) => rule,
            other => panic!("`{path}` should be refused, got {other:?}"),
        }
    }

    #[test]
    fn canonical_paths_are_accepted_as_written() {
        for path in [
            "hero.png",
            "sprites/hero/walk.png",
            ".hidden/file",
            "Hero Walk/Frame 01.PNG",
            "été/ã.ron",
        ] {
            assert_eq!(VirtualPath::new(path).unwrap().as_str(), path);
        }
    }

    #[test]
    fn a_path_moves_with_the_entry_holding_it() {
        let path = |text: &str| VirtualPath::new(text).unwrap();
        let (from, to) = (path("sprites/cup"), path("sprites/pieces/cup"));
        assert_eq!(path("sprites/cup").moved(&from, &to), Some(to.clone()));
        assert_eq!(
            path("sprites/cup/sprite.ron").moved(&from, &to),
            Some(path("sprites/pieces/cup/sprite.ron"))
        );
        assert_eq!(path("sprites/cup_2/sprite.ron").moved(&from, &to), None);
        assert_eq!(path("sprites").moved(&from, &to), None);
        assert_eq!(
            path("scenes/a.scene.ron").moved(&path("scenes"), &path("levels")),
            Some(path("levels/a.scene.ron"))
        );
        assert_eq!(path("a").moved(&VirtualPath::ROOT, &path("b")), None);
        assert_eq!(
            path("top.txt").moved(&path("top.txt"), &path("dir/top.txt")),
            Some(path("dir/top.txt"))
        );
    }

    #[test]
    fn paths_lie_within_themselves_and_their_ancestors() {
        let path = |text: &str| VirtualPath::new(text).unwrap();
        assert!(path("sprites/cup").is_within(&path("sprites/cup")));
        assert!(path("sprites/cup/sprite.ron").is_within(&path("sprites")));
        assert!(path("sprites").is_within(&VirtualPath::ROOT));
        assert!(!path("sprites/cup_2").is_within(&path("sprites/cup")));
        assert!(!path("sprites").is_within(&path("sprites/cup")));
    }

    #[test]
    fn empty_path_is_the_root() {
        let root = VirtualPath::new("").unwrap();
        assert!(root.is_root());
        assert_eq!(root, VirtualPath::ROOT);
        assert_eq!(root.names().count(), 0);
    }

    #[test]
    fn empty_names_are_refused() {
        for path in ["/hero.png", "sprites/", "sprites//hero.png", "/"] {
            assert_eq!(rule_of(path), PathRule::EmptyName, "{path}");
        }
    }

    #[test]
    fn relative_names_are_refused() {
        for path in [".", "..", "./hero.png", "sprites/../hero.png", "sprites/.."] {
            assert_eq!(rule_of(path), PathRule::RelativeName, "{path}");
        }
    }

    #[test]
    fn backslashes_are_refused() {
        assert_eq!(rule_of("sprites\\hero.png"), PathRule::Backslash);
    }

    #[test]
    fn characters_windows_refuses_are_refused() {
        for character in FORBIDDEN_CHARACTERS
            .into_iter()
            .chain(['\0', '\n', '\u{1f}'])
        {
            let path = format!("sprites/a{character}b.png");
            assert_eq!(
                rule_of(&path),
                PathRule::ForbiddenCharacter(character),
                "{path:?}"
            );
        }
    }

    #[test]
    fn trailing_dots_and_spaces_are_refused() {
        for path in ["hero.", "hero ", "sprites./hero.png", "sprites /hero.png"] {
            assert_eq!(rule_of(path), PathRule::TrailingDotOrSpace, "{path}");
        }
    }

    #[test]
    fn device_names_are_refused_whatever_their_case_and_extension() {
        for path in [
            "con",
            "sprites/NUL.png",
            "Aux.tar.gz",
            "com1",
            "LPT9.txt",
            "prn .txt",
        ] {
            assert_eq!(rule_of(path), PathRule::ReservedName, "{path}");
        }
    }

    #[test]
    fn names_merely_starting_like_device_names_are_accepted() {
        for path in [
            "console.ron",
            "nullable",
            "com10",
            "lpt",
            "comx.png",
            "auxiliary/file",
        ] {
            assert!(VirtualPath::new(path).is_ok(), "{path}");
        }
    }

    #[test]
    fn joining_a_name_gives_the_same_path_as_writing_it() {
        let sprites = VirtualPath::new("sprites").unwrap();
        assert_eq!(
            sprites.join("hero.png").unwrap(),
            VirtualPath::new("sprites/hero.png").unwrap()
        );
        assert_eq!(VirtualPath::ROOT.join("sprites").unwrap(), sprites);
    }

    #[test]
    fn joining_refuses_invalid_names_and_separators() {
        let sprites = VirtualPath::new("sprites").unwrap();
        for (name, expected) in [
            ("..", PathRule::RelativeName),
            ("", PathRule::EmptyName),
            ("hero/walk.png", PathRule::ForbiddenCharacter(SEPARATOR)),
            ("a?.png", PathRule::ForbiddenCharacter('?')),
        ] {
            match sprites.join(name) {
                Err(Error::InvalidPath { rule, .. }) => assert_eq!(rule, expected, "{name}"),
                other => panic!("`{name}` should be refused, got {other:?}"),
            }
        }
    }

    #[test]
    fn file_name_is_the_last_name() {
        assert_eq!(
            VirtualPath::new("sprites/hero/walk.png")
                .unwrap()
                .file_name(),
            "walk.png"
        );
        assert_eq!(
            VirtualPath::new("hero.png").unwrap().file_name(),
            "hero.png"
        );
        assert_eq!(VirtualPath::ROOT.file_name(), "");
    }

    #[test]
    fn the_parent_is_the_path_without_its_last_name() {
        let walk = VirtualPath::new("sprites/hero/walk.png").unwrap();
        assert_eq!(walk.parent(), VirtualPath::new("sprites/hero").unwrap());
        assert_eq!(
            VirtualPath::new("hero.png").unwrap().parent(),
            VirtualPath::ROOT
        );
        assert_eq!(VirtualPath::ROOT.parent(), VirtualPath::ROOT);
    }

    #[test]
    fn children_lie_directly_in_their_directory() {
        let sprites = VirtualPath::new("sprites").unwrap().descendant_prefix();
        assert!(
            VirtualPath::new("sprites/hero.png")
                .unwrap()
                .is_child_of_prefix(&sprites)
        );
        assert!(
            !VirtualPath::new("sprites/hero/walk.png")
                .unwrap()
                .is_child_of_prefix(&sprites)
        );
        assert!(
            !VirtualPath::new("sprites2/hero.png")
                .unwrap()
                .is_child_of_prefix(&sprites)
        );
        assert!(
            !VirtualPath::new("sprites")
                .unwrap()
                .is_child_of_prefix(&sprites)
        );
        let root = VirtualPath::ROOT.descendant_prefix();
        assert!(
            VirtualPath::new("sprites")
                .unwrap()
                .is_child_of_prefix(&root)
        );
        assert!(
            !VirtualPath::new("sprites/hero.png")
                .unwrap()
                .is_child_of_prefix(&root)
        );
    }

    #[test]
    fn paths_are_written_as_their_text_and_checked_when_read() {
        let path = VirtualPath::new("sprites/hero.png").unwrap();
        assert_eq!(ron::to_string(&path).unwrap(), "\"sprites/hero.png\"");
        assert_eq!(
            ron::from_str::<VirtualPath>("\"sprites/hero.png\"").unwrap(),
            path
        );
        let refused = ron::from_str::<VirtualPath>("\"sprites//hero.png\"").unwrap_err();
        assert_eq!(
            refused.code.to_string(),
            "invalid virtual path `sprites//hero.png`: a name is empty (leading, trailing or doubled `/`)"
        );
    }
}
