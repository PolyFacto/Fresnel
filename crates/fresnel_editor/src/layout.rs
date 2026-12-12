//! The layout of the panels kept between sessions: egui's memory (the panels' sizes, the sections open), saved as
//! RON when the editor closes and read back when it opens.

use std::fs;
use std::path::Path;

use egui::{Context, Memory};
use fresnel_core::{info, warn};

/// Gives `context` the layout saved at `path`. Without a saved layout, the panels take their default sizes; a
/// layout that cannot be read is left aside, with a warning.
pub(crate) fn load_layout(context: &Context, path: &Path) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            info!(
                "no editor layout read from `{}` ({error}): the default one",
                path.display()
            );
            return;
        }
    };
    match ron::from_str::<Memory>(&text) {
        Ok(memory) => context.memory_mut(|current| *current = memory),
        Err(error) => warn!(
            "editor layout `{}` cannot be read, the default one instead: {error}",
            path.display()
        ),
    }
}

/// Saves the layout of `context` at `path`, creating its directory if needed. A failure is logged: the next
/// session opens with the layout saved before.
pub(crate) fn save_layout(context: &Context, path: &Path) {
    let text = match context.memory(ron::to_string) {
        Ok(text) => text,
        Err(error) => {
            warn!("editor layout not saved: {error}");
            return;
        }
    };
    let written = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, text));
    match written {
        Ok(()) => info!("editor layout saved to `{}`", path.display()),
        Err(error) => warn!("editor layout not saved to `{}`: {error}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use egui::Id;

    use super::*;

    /// A value egui keeps between sessions, as a panel's size is.
    const KEPT: u32 = 42;

    fn file(test: &str) -> PathBuf {
        std::env::temp_dir()
            .join("fresnel_editor_tests")
            .join(test)
            .join("layout.ron")
    }

    fn kept(context: &Context) -> Option<u32> {
        context.memory_mut(|memory| memory.data.get_persisted(Id::NULL.with("kept")))
    }

    #[test]
    fn a_saved_layout_is_read_back() {
        let path = file("round_trip");
        let saved = Context::default();
        saved.memory_mut(|memory| memory.data.insert_persisted(Id::NULL.with("kept"), KEPT));
        save_layout(&saved, &path);
        let read = Context::default();
        load_layout(&read, &path);
        assert_eq!(kept(&read), Some(KEPT));
    }

    #[test]
    fn a_missing_or_broken_layout_leaves_the_default_one() {
        let missing = Context::default();
        load_layout(&missing, &file("missing"));
        assert_eq!(kept(&missing), None);

        let path = file("broken");
        fs::create_dir_all(path.parent().expect("in a directory")).expect("temporary directory");
        fs::write(&path, "not a layout").expect("temporary file");
        let broken = Context::default();
        load_layout(&broken, &path);
        assert_eq!(kept(&broken), None);
    }
}
