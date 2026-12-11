//! The scripts a game runs, a resource: one virtual machine, the script files, and each script's progress.

use fresnel_assets::{Assets, VirtualFileSystem, VirtualPath};
use fresnel_core::profile_set;
use fresnel_ecs::Resource;

use crate::files::ScriptFiles;
use crate::running::{Loader, RunningScript};
use crate::vm::ScriptVm;
use crate::{Error, Script};

/// Where a script the game runs stands ([`Scripts::status`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptStatus {
    /// Its file, or a module it requires, is not loaded yet; or its file failed to load and waits for a fix.
    Loading,
    /// Its functions are called at each tick.
    Running,
    /// An error stopped it; it runs again once its file, or a module it requires, changes.
    Stopped,
}

/// The scripts of a game, a resource, run at each tick of the simulation in the order they were added
/// ([`add_script`](crate::add_script)).
///
/// One sandboxed virtual machine runs them all, each with globals of its own.
#[derive(Debug)]
pub struct Scripts {
    vm: ScriptVm,
    files: ScriptFiles,
    scripts: Vec<RunningScript>,
}

impl Resource for Scripts {}

impl Scripts {
    /// No script, in a virtual machine whose `math.random` starts from `seed`.
    pub(crate) fn new(seed: u64) -> Result<Self, Error> {
        Ok(Self {
            vm: ScriptVm::new(seed)?,
            files: ScriptFiles::default(),
            scripts: Vec::new(),
        })
    }

    /// Runs the script at `path` from the next tick on. A path added again changes nothing.
    pub(crate) fn add(&mut self, path: &VirtualPath) -> Result<(), Error> {
        if self.status(path).is_none() {
            let state = self.vm.new_table().map_err(Error::Vm)?;
            self.scripts.push(RunningScript::new(path.clone(), state));
        }
        Ok(())
    }

    /// Where the script at `path` stands, or `None` if the game does not run it.
    #[must_use]
    pub fn status(&self, path: &VirtualPath) -> Option<ScriptStatus> {
        self.find(path).map(RunningScript::status)
    }

    /// The table the script at `path` keeps its state in.
    #[cfg(test)]
    pub(crate) fn state(&self, path: &VirtualPath) -> Option<&mlua::Table> {
        self.find(path).map(RunningScript::state)
    }

    fn find(&self, path: &VirtualPath) -> Option<&RunningScript> {
        self.scripts.iter().find(|script| script.path() == path)
    }

    /// Runs every script for one tick, after taking in the script files loaded or reloaded in `assets` since the
    /// previous tick. Their files are read from `files`.
    pub(crate) fn tick(&mut self, files: &VirtualFileSystem, assets: &mut Assets<Script>) {
        let changed = self.files.update(assets, &mut self.vm.code());
        if changed.has_module {
            self.vm.code().forget_loaded_modules();
        }
        for script in &mut self.scripts {
            if changed.has_module || changed.paths.contains(script.path()) {
                script.run_file_again();
            }
            script.tick(Loader {
                vm: &self.vm,
                script_files: &mut self.files,
                files,
                assets,
            });
        }
        profile_set!("script.scripts", self.scripts.len() as u64);
        profile_set!("script.memory_bytes", self.vm.used_memory() as u64);
    }
}
