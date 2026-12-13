//! What the content browser lists: the entries of a folder, or those of its whole tree a search or a filter keeps,
//! each of a kind. A packed sprite's folder (holding `sprite.ron`) is one item, never opened: the tools write it.

use egui::Color32;
use fresnel_assets::{EntryKind, VirtualFileSystem, VirtualPath};

use crate::content_ops::SCRIPT_EXTENSION;
use crate::document::{PREFAB_EXTENSION, SCENE_EXTENSION};
use crate::thumbnails::SPRITE_FILE;

/// The color of a folder's glyph: a cardboard tan, as file managers draw folders.
pub(crate) const FOLDER_COLOR: Color32 = Color32::from_rgb(214, 178, 110);
/// The color marking prefabs, under their tiles.
const PREFAB_COLOR: Color32 = Color32::from_rgb(80, 150, 230);
/// The color marking packed sprites.
const SPRITE_COLOR: Color32 = Color32::from_rgb(90, 190, 110);
/// The color marking scenes.
const SCENE_COLOR: Color32 = Color32::from_rgb(235, 150, 60);
/// The color marking Luau scripts.
const SCRIPT_COLOR: Color32 = Color32::from_rgb(170, 110, 220);
/// The color marking other files.
const OTHER_COLOR: Color32 = Color32::from_gray(140);

/// What an item of the content is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ItemKind {
    Folder,
    Prefab,
    /// A packed sprite: its folder.
    Sprite,
    Scene,
    Script,
    Other,
}

impl ItemKind {
    /// The kinds the browser's filters keep, in the order it shows them.
    pub(crate) const FILTERED: [Self; 5] = [
        Self::Prefab,
        Self::Sprite,
        Self::Scene,
        Self::Script,
        Self::Other,
    ];

    /// The kind of the entry at `path` of `files`, of `kind`.
    pub(crate) fn of(files: &VirtualFileSystem, path: &VirtualPath, kind: EntryKind) -> Self {
        let name = path.as_str();
        match kind {
            EntryKind::Directory if is_sprite(files, path) => Self::Sprite,
            EntryKind::Directory => Self::Folder,
            EntryKind::File if name.ends_with(PREFAB_EXTENSION) => Self::Prefab,
            EntryKind::File if name.ends_with(SCENE_EXTENSION) => Self::Scene,
            EntryKind::File if name.ends_with(SCRIPT_EXTENSION) => Self::Script,
            EntryKind::File => Self::Other,
        }
    }

    /// Its name in the filters, plural.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Folder => "Folders",
            Self::Prefab => "Prefabs",
            Self::Sprite => "Sprites",
            Self::Scene => "Scenes",
            Self::Script => "Scripts",
            Self::Other => "Other",
        }
    }

    /// The glyph a tile without a thumbnail shows.
    pub(crate) fn glyph(self) -> &'static str {
        match self {
            Self::Folder => "📁",
            Self::Prefab => "📦",
            Self::Sprite => "🖼",
            Self::Scene => "🎬",
            Self::Script => "📜",
            Self::Other => "🗋",
        }
    }

    /// The color marking it under its tile; none for a folder.
    pub(crate) fn color(self) -> Option<Color32> {
        match self {
            Self::Folder => None,
            Self::Prefab => Some(PREFAB_COLOR),
            Self::Sprite => Some(SPRITE_COLOR),
            Self::Scene => Some(SCENE_COLOR),
            Self::Script => Some(SCRIPT_COLOR),
            Self::Other => Some(OTHER_COLOR),
        }
    }
}

/// An item the browser lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) path: VirtualPath,
    pub(crate) kind: ItemKind,
}

impl Item {
    /// What dragging it into the scene view places: a prefab's file, a packed sprite's description.
    pub(crate) fn placeable(&self) -> Option<VirtualPath> {
        match self.kind {
            ItemKind::Prefab => Some(self.path.clone()),
            ItemKind::Sprite => self.path.join(SPRITE_FILE).ok(),
            ItemKind::Folder | ItemKind::Scene | ItemKind::Script | ItemKind::Other => None,
        }
    }
}

/// What the browser shows: a folder's items, or those of its tree a search or the filters keep.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Query<'a> {
    pub(crate) folder: &'a VirtualPath,
    /// Text the items' names must hold, whatever its case; empty keeps every name.
    pub(crate) search: &'a str,
    /// The kinds kept; none keeps every kind.
    pub(crate) kinds: &'a [ItemKind],
}

impl Query<'_> {
    /// Whether the query looks through the folder's whole tree rather than at the folder alone.
    pub(crate) fn is_searching(&self) -> bool {
        !self.search.is_empty() || !self.kinds.is_empty()
    }
}

/// The items `query` shows of the content `files`: the folder's own entries, folders first, each group by name
/// whatever its case; or, searching, every item of its tree the search and the filters keep (folders only when no
/// filter is on), by path.
pub(crate) fn items(files: &VirtualFileSystem, query: Query<'_>) -> Vec<Item> {
    if !query.is_searching() {
        let mut found = children(files, query.folder);
        found.sort_by_cached_key(|item| {
            (
                item.kind != ItemKind::Folder,
                item.path.file_name().to_lowercase(),
            )
        });
        return found;
    }
    let search = query.search.to_lowercase();
    let is_kept = |item: &Item| {
        let is_kind_kept = if query.kinds.is_empty() {
            true
        } else {
            query.kinds.contains(&item.kind)
        };
        is_kind_kept && item.path.file_name().to_lowercase().contains(&search)
    };
    let mut found = Vec::new();
    let mut folders = vec![query.folder.clone()];
    while let Some(folder) = folders.pop() {
        for item in children(files, &folder) {
            if item.kind == ItemKind::Folder {
                folders.push(item.path.clone());
            }
            if is_kept(&item) {
                found.push(item);
            }
        }
    }
    found.sort_by(|first, second| first.path.cmp(&second.path));
    found
}

/// The folders lying directly in `folder` of `files`, packed sprites left out, by name whatever its case.
pub(crate) fn folders(files: &VirtualFileSystem, folder: &VirtualPath) -> Vec<VirtualPath> {
    let mut found: Vec<VirtualPath> = children(files, folder)
        .into_iter()
        .filter(|item| item.kind == ItemKind::Folder)
        .map(|item| item.path)
        .collect();
    found.sort_by_cached_key(|path| path.file_name().to_lowercase());
    found
}

/// The entries lying directly in `folder` of `files`, as items.
fn children(files: &VirtualFileSystem, folder: &VirtualPath) -> Vec<Item> {
    let Ok(entries) = files.list(folder) else {
        return Vec::new();
    };
    entries
        .map(|entry| Item {
            kind: ItemKind::of(files, entry.path, entry.kind),
            path: entry.path.clone(),
        })
        .collect()
}

/// Whether the folder at `path` of `files` is a packed sprite's: it holds its description.
fn is_sprite(files: &VirtualFileSystem, path: &VirtualPath) -> bool {
    path.join(SPRITE_FILE)
        .is_ok_and(|description| files.exists(&description))
}

/// The name a copy of the entry called `name` gets at first: `_copy` after its stem, before its extensions
/// (`course_copy.scene.ron`).
pub(crate) fn copy_name(name: &str) -> String {
    match name
        .char_indices()
        .find(|&(index, character)| index > 0 && character == '.')
    {
        Some((dot, _)) => format!("{}_copy{}", &name[..dot], &name[dot..]),
        None => format!("{name}_copy"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestContent;

    fn path(text: &str) -> VirtualPath {
        VirtualPath::new(text).expect("a valid test path")
    }

    fn content(test: &str) -> TestContent {
        let content = TestContent::new(test);
        content
            .file("sprites/cup/sprite.ron", "()")
            .file("sprites/cup/albedo_0.ftex", "")
            .file("sprites/Kit/tree/sprite.ron", "()")
            .file("scenes/course.scene.ron", "()")
            .file("prefabs/cup.prefab.ron", "()")
            .file("scripts/rules.luau", "")
            .file("Notes.txt", "")
            .file("b.txt", "");
        content
    }

    fn listed(files: &VirtualFileSystem, query: Query<'_>) -> Vec<(String, ItemKind)> {
        items(files, query)
            .into_iter()
            .map(|item| (item.path.to_string(), item.kind))
            .collect()
    }

    #[test]
    fn a_folder_lists_its_folders_first_and_its_sprites_as_items() {
        let content = content("browser_items_folder");
        let files = content.mount();
        let root = VirtualPath::ROOT;
        let query = Query {
            folder: &root,
            search: "",
            kinds: &[],
        };
        let names: Vec<String> = listed(&files, query)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            names,
            [
                "prefabs",
                "scenes",
                "scripts",
                "sprites",
                "b.txt",
                "Notes.txt"
            ]
        );
        let sprites = path("sprites");
        let query = Query {
            folder: &sprites,
            ..query
        };
        assert_eq!(
            listed(&files, query),
            [
                ("sprites/Kit".to_owned(), ItemKind::Folder),
                ("sprites/cup".to_owned(), ItemKind::Sprite)
            ]
        );
        assert_eq!(folders(&files, &sprites), [path("sprites/Kit")]);
    }

    #[test]
    fn a_search_looks_through_the_whole_tree_and_filters_keep_kinds() {
        let content = content("browser_items_search");
        let files = content.mount();
        let root = VirtualPath::ROOT;
        let search = Query {
            folder: &root,
            search: "CUP",
            kinds: &[],
        };
        assert_eq!(
            listed(&files, search),
            [
                ("prefabs/cup.prefab.ron".to_owned(), ItemKind::Prefab),
                ("sprites/cup".to_owned(), ItemKind::Sprite)
            ]
        );
        let sprites = Query {
            folder: &root,
            search: "",
            kinds: &[ItemKind::Sprite],
        };
        assert_eq!(
            listed(&files, sprites),
            [
                ("sprites/Kit/tree".to_owned(), ItemKind::Sprite),
                ("sprites/cup".to_owned(), ItemKind::Sprite)
            ]
        );
    }

    #[test]
    fn prefabs_and_sprites_are_placed() {
        let prefab = Item {
            path: path("prefabs/cup.prefab.ron"),
            kind: ItemKind::Prefab,
        };
        assert_eq!(prefab.placeable(), Some(path("prefabs/cup.prefab.ron")));
        let sprite = Item {
            path: path("sprites/cup"),
            kind: ItemKind::Sprite,
        };
        assert_eq!(sprite.placeable(), Some(path("sprites/cup/sprite.ron")));
        let scene = Item {
            path: path("scenes/course.scene.ron"),
            kind: ItemKind::Scene,
        };
        assert_eq!(scene.placeable(), None);
    }

    #[test]
    fn a_copy_is_named_after_its_stem() {
        assert_eq!(copy_name("course.scene.ron"), "course_copy.scene.ron");
        assert_eq!(copy_name("cup"), "cup_copy");
        assert_eq!(copy_name(".hidden"), ".hidden_copy");
    }
}
