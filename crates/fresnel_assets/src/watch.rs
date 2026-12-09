//! Hot reload, in development builds: the layers' directories are watched, and after each burst of changes the
//! virtual file system is scanned again, so that the assets of the files that changed reload.

use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use fresnel_ecs::{ResMut, Resource};
use notify::event::{AccessKind, AccessMode, MetadataKind, ModifyKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::VirtualFileSystem;
use crate::burst::Burst;

/// Watches the directories of the layers of the [`VirtualFileSystem`] resource, and scans them again after each
/// burst of changes: the files that changed then reload in every [`Assets`](crate::Assets) holding them, at their
/// next update. A resource, with the `dev` feature only: shipped games never reload.
///
/// A burst ends once no change was seen for a fifth of a second, so that an export writing many files reloads
/// once. Layers mounted later are watched from the next [`update`](Self::update). If the system refuses to watch a
/// directory, a warning says so and the game runs on without hot reload for it.
#[derive(Debug)]
pub struct ContentWatcher {
    /// `None` if the system refused to watch anything.
    watcher: Option<RecommendedWatcher>,
    /// Behind a mutex only because a receiver is not `Sync`, which resources must be. It is only reached
    /// through `&mut self`, which needs no locking ([`Mutex::get_mut`]).
    events: Mutex<Receiver<notify::Result<Event>>>,
    /// Layers watched so far, from the first in mount order.
    watched_layers: usize,
    burst: Burst,
}

impl Resource for ContentWatcher {}

impl Default for ContentWatcher {
    fn default() -> Self {
        let (sender, events) = mpsc::channel();
        let watcher = notify::recommended_watcher(sender)
            .inspect_err(|error| {
                fresnel_core::warn!(
                    "hot reload: cannot watch files: {error}; content will not reload"
                );
            })
            .ok();
        Self {
            watcher,
            events: Mutex::new(events),
            watched_layers: 0,
            burst: Burst::default(),
        }
    }
}

impl ContentWatcher {
    /// A watcher, watching nothing until its first [`update`](Self::update).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Watches the layers of `files` mounted since the previous call, gathers the changes seen since, and, once
    /// a burst of changes is over, scans `files` again ([`VirtualFileSystem::refresh`]). Called once per frame by
    /// [`watch_content`].
    pub fn update(&mut self, files: &mut VirtualFileSystem) {
        self.watch_new_layers(files);
        let now = Instant::now();
        let events = self
            .events
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        for event in events.try_iter() {
            match event {
                Ok(event) if is_content_change(event.kind) => self.burst.record(event.paths, now),
                Ok(_) => {}
                Err(error) => fresnel_core::warn!("hot reload: {error}"),
            }
        }
        let Some(touched) = self.burst.take_if_over(now) else {
            return;
        };
        match files.refresh(&touched) {
            Ok([]) => {}
            Ok(changed) => {
                let names: Vec<String> = changed.iter().map(|path| format!("`{path}`")).collect();
                fresnel_core::info!("hot reload: changed {}", names.join(", "));
            }
            Err(error) => {
                fresnel_core::warn!(
                    "hot reload: {error}; tried again at the next change of the content"
                );
                self.burst.keep(touched);
            }
        }
    }

    fn watch_new_layers(&mut self, files: &VirtualFileSystem) {
        let Some(watcher) = &mut self.watcher else {
            return;
        };
        for root in files.layer_roots().skip(self.watched_layers) {
            match watcher.watch(root, RecursiveMode::Recursive) {
                Ok(()) => fresnel_core::info!("hot reload: watching `{}`", root.display()),
                Err(error) => fresnel_core::warn!(
                    "hot reload: cannot watch `{}`: {error}; its changes will not reload",
                    root.display()
                ),
            }
            self.watched_layers += 1;
        }
    }
}

/// Whether an event of `kind` may change what files hold: not opening or reading them, as loading assets does.
fn is_content_change(kind: EventKind) -> bool {
    match kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_)
        | EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime)) => false,
        _ => true,
    }
}

/// System keeping the [`VirtualFileSystem`] resource up to date with its directories, once per frame (see
/// [`ContentWatcher::update`]). Runs before [`update_assets`](crate::update_assets), so that assets reload in
/// the same frame.
pub fn watch_content(mut watcher: ResMut<ContentWatcher>, mut files: ResMut<VirtualFileSystem>) {
    watcher.update(&mut files);
}

#[cfg(test)]
mod tests {
    use notify::event::{CreateKind, DataChange, RemoveKind};

    use super::*;

    #[test]
    fn writing_creating_and_removing_change_content() {
        for kind in [
            EventKind::Create(CreateKind::File),
            EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            EventKind::Remove(RemoveKind::File),
            EventKind::Access(AccessKind::Close(AccessMode::Write)),
            EventKind::Any,
        ] {
            assert!(is_content_change(kind), "{kind:?}");
        }
    }

    #[test]
    fn reading_changes_no_content() {
        for kind in [
            EventKind::Access(AccessKind::Open(AccessMode::Read)),
            EventKind::Access(AccessKind::Close(AccessMode::Read)),
            EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime)),
        ] {
            assert!(!is_content_change(kind), "{kind:?}");
        }
    }
}
