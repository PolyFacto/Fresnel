//! The script files of a game: asked for from its content, and their code kept in step with their loads and
//! reloads.

use std::collections::{BTreeMap, BTreeSet};

use fresnel_assets::{Assets, Handle, LoadState, VirtualFileSystem, VirtualPath};

use crate::ScriptFile;
use crate::modules::ModuleCode;

/// Every script file asked for, as a script run by the game or as a module required by one.
#[derive(Debug, Default)]
pub(crate) struct ScriptFiles {
    handles: BTreeMap<VirtualPath, Handle<ScriptFile>>,
    /// The files required as modules.
    modules: BTreeSet<VirtualPath>,
    /// How many entries of [`Assets::reloaded`] were already seen.
    reloads_seen: usize,
}

/// The script files whose code changed during an update.
#[derive(Debug, Default)]
pub(crate) struct ChangedFiles {
    pub(crate) paths: Vec<VirtualPath>,
    /// Whether one of them is required as a module: every script requiring it must run its file again.
    pub(crate) has_module: bool,
}

impl ScriptFiles {
    /// The handle of the script file at `path`, asked for from `assets` the first time.
    pub(crate) fn request(
        &mut self,
        path: &VirtualPath,
        files: &VirtualFileSystem,
        assets: &mut Assets<ScriptFile>,
    ) -> Handle<ScriptFile> {
        *self
            .handles
            .entry(path.clone())
            .or_insert_with(|| assets.load(files, path))
    }

    /// Asks for the module at `path`, required by a script, and returns where its load stands.
    pub(crate) fn request_module(
        &mut self,
        path: &VirtualPath,
        files: &VirtualFileSystem,
        assets: &mut Assets<ScriptFile>,
    ) -> LoadState {
        self.modules.insert(path.clone());
        let handle = self.request(path, files, assets);
        assets
            .state(handle)
            .expect("the handle comes from these assets")
    }

    /// Copies into `code` the code of the files loaded or reloaded since the previous update, and returns those
    /// that reloaded.
    pub(crate) fn update(
        &mut self,
        assets: &Assets<ScriptFile>,
        code: &mut ModuleCode,
    ) -> ChangedFiles {
        let mut changed = ChangedFiles::default();
        let reloaded = assets.reloaded();
        for &handle in reloaded.get(self.reloads_seen..).unwrap_or_default() {
            let (Some(path), Some(script)) = (assets.path(handle), assets.get(handle)) else {
                continue;
            };
            code.insert(path.clone(), script.bytecode().clone());
            changed.has_module |= self.modules.contains(path);
            changed.paths.push(path.clone());
        }
        self.reloads_seen = reloaded.len();
        for (path, &handle) in &self.handles {
            if !code.contains(path)
                && let Some(script) = assets.get(handle)
            {
                code.insert(path.clone(), script.bytecode().clone());
            }
        }
        changed
    }
}
