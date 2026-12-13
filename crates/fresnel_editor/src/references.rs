//! The paths content files name, found and rewritten when entries of the content move: in scene and prefab files,
//! as text, only their string literals naming a moved entry changing, the rest of the file byte for byte (its
//! comments, its layout); in the saved forms of the open scene's components and of its history; and in Luau
//! scripts and other files, which are only pointed at, line by line, never rewritten.

use fresnel_assets::{SceneValue, Shape, VirtualPath};

/// An entry of the content moved, from where to where.
pub(crate) type Move = (VirtualPath, VirtualPath);

/// A line of a file naming a path, which a move or a removal leaves naming nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mention {
    /// Its line number, from 1.
    pub(crate) line: usize,
    /// Its text, trimmed.
    pub(crate) text: String,
}

/// The text `path` names once every move of `moves` was made, in order; `None` if it names no path they move.
fn moved_text(path: &str, moves: &[Move]) -> Option<String> {
    let mut current = VirtualPath::new(path).ok()?;
    let mut has_moved = false;
    for (from, to) in moves {
        if let Some(moved) = current.moved(from, to) {
            current = moved;
            has_moved = true;
        }
    }
    has_moved.then(|| current.as_str().to_owned())
}

/// `text`, a RON file (a scene, a prefab), with each of its string literals naming an entry `moves` move, or a path
/// inside one, naming where it went; `None` if it names none. Nothing else changes: comments, spaces, other texts.
/// Literals holding an escape (`\`) are left alone: no path of the content holds one.
pub(crate) fn rewrite_ron(text: &str, moves: &[Move]) -> Option<String> {
    let mut rewritten = String::with_capacity(text.len());
    let mut copied_up_to = 0;
    for (start, end) in string_literals(text) {
        let content = &text[start..end];
        if content.contains('\\') {
            continue;
        }
        if let Some(moved) = moved_text(content, moves) {
            rewritten.push_str(&text[copied_up_to..start]);
            rewritten.push_str(&moved);
            copied_up_to = end;
        }
    }
    if copied_up_to == 0 {
        return None;
    }
    rewritten.push_str(&text[copied_up_to..]);
    Some(rewritten)
}

/// Whether `text`, a RON file, names `path` or a path inside it in one of its string literals.
pub(crate) fn ron_names(text: &str, path: &VirtualPath) -> bool {
    string_literals(text).any(|(start, end)| {
        VirtualPath::new(&text[start..end]).is_ok_and(|named| named.is_within(path))
    })
}

/// Where the content of each string literal of `text`, RON, lies: from after its opening quote to before its
/// closing one. Comments (`//`, `/* */`, nested), character literals and raw strings (`r#"..."#`) are skipped.
fn string_literals(text: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let bytes = text.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < bytes.len() {
            match (bytes[at], bytes.get(at + 1)) {
                (b'/', Some(b'/')) => {
                    at = text[at..].find('\n').map_or(bytes.len(), |end| at + end);
                }
                (b'/', Some(b'*')) => at = block_comment_end(bytes, at),
                (b'\'', _) => at = quoted_end(bytes, at, b'\''),
                (b'r', Some(b'"' | b'#')) if is_word_start(bytes, at) => {
                    at = raw_string_end(bytes, at);
                }
                (b'"', _) => {
                    let start = at + 1;
                    at = quoted_end(bytes, at, b'"');
                    return Some((start, at.saturating_sub(1).max(start)));
                }
                _ => at += 1,
            }
        }
        None
    })
}

/// Whether the byte at `at` of `bytes` starts a word: no letter, digit or `_` before it.
fn is_word_start(bytes: &[u8], at: usize) -> bool {
    at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_')
}

/// Where the text quoted by `quote` starting at `at` of `bytes` ends, after its closing quote; escapes skipped.
fn quoted_end(bytes: &[u8], at: usize, quote: u8) -> usize {
    let mut index = at + 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 2,
            byte if byte == quote => return index + 1,
            _ => index += 1,
        }
    }
    bytes.len()
}

/// Where the block comment starting at `at` of `bytes` ends, after its closing `*/`; comments nest, as RON's do.
fn block_comment_end(bytes: &[u8], at: usize) -> usize {
    let mut depth = 0_usize;
    let mut index = at;
    while index + 1 < bytes.len() {
        match (bytes[index], bytes[index + 1]) {
            (b'/', b'*') => {
                depth += 1;
                index += 2;
            }
            (b'*', b'/') => {
                depth -= 1;
                index += 2;
                if depth == 0 {
                    return index;
                }
            }
            _ => index += 1,
        }
    }
    bytes.len()
}

/// Where the raw string starting at `at` of `bytes` (`r"..."`, `r#"..."#`) ends, after its closing quote and
/// hashes.
fn raw_string_end(bytes: &[u8], at: usize) -> usize {
    let hashes = bytes[at + 1..]
        .iter()
        .take_while(|&&byte| byte == b'#')
        .count();
    let open = at + 1 + hashes;
    if bytes.get(open) != Some(&b'"') {
        return at + 1;
    }
    let mut index = open + 1;
    while index < bytes.len() {
        let closes = bytes[index] == b'"'
            && bytes[index + 1..]
                .iter()
                .take(hashes)
                .filter(|&&byte| byte == b'#')
                .count()
                == hashes;
        if closes {
            return index + 1 + hashes;
        }
        index += 1;
    }
    bytes.len()
}

/// The lines of `text` naming `path` or a path inside it: the path's text standing alone, neither part of a
/// longer name (`sprites/cup` in `sprites/cup_2`) nor of a longer path's middle (`old/sprites/cup`).
pub(crate) fn mentions(text: &str, path: &VirtualPath) -> Vec<Mention> {
    let needle = path.as_str();
    if needle.is_empty() {
        return Vec::new();
    }
    text.lines()
        .enumerate()
        .filter(|(_, line)| {
            line.match_indices(needle).any(|(start, _)| {
                let before = line[..start].chars().next_back();
                let after = line[start + needle.len()..].chars().next();
                !before.is_some_and(|character| is_path_character(character) || character == '/')
                    && !after.is_some_and(is_path_character)
            })
        })
        .map(|(index, line)| Mention {
            line: index + 1,
            text: line.trim().to_owned(),
        })
        .collect()
}

/// Whether `character` may continue a name of a path: what would make a match part of a longer name.
fn is_path_character(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '-' | '.')
}

/// Makes each text of `value`, a component's saved form, naming an entry `moves` move, or a path inside one, name
/// where it went; returns whether any did.
pub(crate) fn rewrite_value(value: &mut SceneValue, moves: &[Move]) -> bool {
    match value {
        SceneValue::String(text) => match moved_text(text, moves) {
            Some(moved) => {
                *text = moved;
                true
            }
            None => false,
        },
        SceneValue::Option(Some(inner)) => rewrite_value(inner, moves),
        SceneValue::Struct { shape, .. } | SceneValue::Variant { shape, .. } => {
            rewrite_shape(shape, moves)
        }
        SceneValue::Seq(values) | SceneValue::Tuple(values) => {
            values.iter_mut().fold(false, |has_changed, value| {
                rewrite_value(value, moves) | has_changed
            })
        }
        SceneValue::Map(entries) => entries.iter_mut().fold(false, |has_changed, (key, value)| {
            rewrite_value(key, moves) | rewrite_value(value, moves) | has_changed
        }),
        _ => false,
    }
}

/// [`rewrite_value`] for what a struct or a variant holds.
fn rewrite_shape(shape: &mut Shape, moves: &[Move]) -> bool {
    match shape {
        Shape::Unit => false,
        Shape::Newtype(inner) => rewrite_value(inner, moves),
        Shape::Tuple(values) => values.iter_mut().fold(false, |has_changed, value| {
            rewrite_value(value, moves) | has_changed
        }),
        Shape::Fields(fields) => fields.iter_mut().fold(false, |has_changed, (_, value)| {
            rewrite_value(value, moves) | has_changed
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> VirtualPath {
        VirtualPath::new(text).expect("a valid test path")
    }

    fn cup_moved() -> Vec<Move> {
        vec![(path("sprites/cup"), path("sprites/pieces/cup"))]
    }

    #[test]
    fn only_the_literals_naming_a_moved_entry_change() {
        let scene = r#"// The hole: "sprites/cup/sprite.ron" stays in this comment.
(
    entities: {
        1: (AnimatedSprite: (sprite: "sprites/cup/sprite.ron"), Tags: ["sprites/cup_2"]),
        2: (AnimatedSprite: (sprite: "sprites/cup/sprite.ron", animation: 'c'), Script: r"sprites/cup"),
        /* a note: "sprites/cup" /* nested */ "sprites/cup" */
    },
)
"#;
        let rewritten = rewrite_ron(scene, &cup_moved()).expect("names the cup");
        assert_eq!(
            rewritten,
            scene.replace(
                r#"(sprite: "sprites/cup/sprite.ron""#,
                r#"(sprite: "sprites/pieces/cup/sprite.ron""#
            )
        );
        assert_eq!(
            rewrite_ron(&rewritten, &cup_moved()),
            None,
            "nothing left to move"
        );
    }

    #[test]
    fn moves_apply_in_order() {
        let moves = [
            (path("sprites/cup"), path("pieces/cup")),
            (path("pieces"), path("kit/pieces")),
        ];
        assert_eq!(
            rewrite_ron(r#"(sprite: "sprites/cup/sprite.ron")"#, &moves).as_deref(),
            Some(r#"(sprite: "kit/pieces/cup/sprite.ron")"#)
        );
    }

    #[test]
    fn a_ron_file_names_what_lies_inside_a_path() {
        let text = r#"(sprite: "sprites/cup/sprite.ron") // "scripts/a.luau""#;
        assert!(ron_names(text, &path("sprites/cup")));
        assert!(ron_names(text, &path("sprites")));
        assert!(
            !ron_names(text, &path("scripts")),
            "a comment names nothing"
        );
        assert!(!ron_names(text, &path("sprites/cu")));
    }

    #[test]
    fn script_lines_mention_a_path_standing_alone() {
        let script = "local cup = \"sprites/cup/sprite.ron\"\n\
                      local other = \"sprites/cup_2/sprite.ron\"\n\
                      local deeper = \"old/sprites/cup\"\n  play(\"sprites/cup\")\n";
        let found = mentions(script, &path("sprites/cup"));
        assert_eq!(
            found,
            [
                Mention {
                    line: 1,
                    text: "local cup = \"sprites/cup/sprite.ron\"".to_owned()
                },
                Mention {
                    line: 4,
                    text: "play(\"sprites/cup\")".to_owned()
                },
            ]
        );
    }

    #[test]
    fn saved_forms_name_where_their_paths_went() {
        let mut value = SceneValue::Struct {
            name: "AnimatedSprite",
            shape: Shape::Fields(vec![
                (
                    "sprite",
                    SceneValue::String("sprites/cup/sprite.ron".to_owned()),
                ),
                ("animation", SceneValue::String("static".to_owned())),
                (
                    "scripts",
                    SceneValue::Seq(vec![SceneValue::Option(Some(Box::new(
                        SceneValue::String("sprites/cup".to_owned()),
                    )))]),
                ),
            ]),
        };
        assert!(rewrite_value(&mut value, &cup_moved()));
        let fields = value.fields().expect("a struct");
        assert_eq!(
            fields[0].1,
            SceneValue::String("sprites/pieces/cup/sprite.ron".to_owned())
        );
        assert_eq!(fields[1].1, SceneValue::String("static".to_owned()));
        assert!(
            !rewrite_value(&mut value, &cup_moved()),
            "nothing left to move"
        );
    }
}
